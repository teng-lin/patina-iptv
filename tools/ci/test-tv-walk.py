#!/usr/bin/env python3
"""The TV walk's judgements on synthetic screens: each fault is flagged, and a sound screen is not."""
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tv-walk"))
import graph  # noqa: E402

try:
    import sight
    from PIL import Image, ImageDraw
except ModuleNotFoundError:  # only the pictures need Pillow
    sight = None

SIZE = (1920, 1080)


def spot(key, **more):
    return dict(dict(key=key, name=key, screen="S", box=[200, 200, 600, 280], contrast=9.0, unlabelled=False, unsaid=False, twins=[]), **more)


def move(n, at, key, to, **more):
    to = to if isinstance(to, dict) else spot(to)
    return dict({"n": n, "from": at, "key": key, "to": to, "heard": True, "settled": True, "left_app": False, "size": SIZE,
                 "nothing": False, "from_screen": "S"}, **more)


def walk(moves, seen=(), complete=True):
    names = {k: k for m in moves for k in (m["from"], m["to"]["key"])}
    return dict(moves=moves, names=names, complete=complete, seen={k: dict(key=k, name=k, step=1) for k in seen})


def kinds(found):
    return sorted(p["kind"] for p in found)


class Moves(unittest.TestCase):
    def test_a_sound_press_has_no_problem(self):
        self.assertEqual(graph.of_move(move(1, "a", "Down", "b")), [])

    def test_a_full_screen_video_has_nothing_to_focus(self):
        self.assertEqual(graph.of_move(move(1, "a", "OK", dict(key="S|full-screen video", name="full-screen video", screen="S", video=True))), [])

    def test_each_fault_of_one_press(self):
        for expected, to, more in (
            ("focus not visible", dict(key="S|", name="no visible focus", screen="S", lost=True, selected=["a"]), {}),
            ("two items look focused", spot("b", twins=["c"]), {}),
            ("weak highlight", spot("b", contrast=2.0), {}),
            ("outside the safe area", spot("b", box=[12, 200, 400, 280]), {}),
            ("focused item cut off", spot("b", box=[200, 988, 600, 1080]), {}),
            ("no label", spot("b", unlabelled=True), {}),
            ("wrong bounds in the tree", spot("b", misplaced=[200, 200, 240, 280]), {}),
            ("focus not in the tree", spot("b", unsaid=True), {}),
            ("unsettled", spot("b"), dict(settled=False)),
            ("key not heard", spot("b"), dict(heard=False)),
        ):
            with self.subTest(expected):
                self.assertEqual(kinds(graph.of_move(move(1, "a", "Down", to, **more))), [expected])

    def test_the_safe_area_is_five_percent(self):
        self.assertEqual(graph.outside_safe([96, 54, 1824, 1026], SIZE), {})
        self.assertEqual(graph.outside_safe([95, 54, 1824, 1028], SIZE), {"left": 1, "bottom": 2})


class Walks(unittest.TestCase):
    def test_a_move_that_comes_back_is_sound(self):
        self.assertEqual(graph.of_walk(walk([move(1, "a", "Down", "b", reverse=dict(to="a", n=2))])), [])

    def test_a_move_that_does_not_reverse(self):
        found = graph.of_walk(walk([move(1, "a", "Right", "b", reverse=dict(to="c", n=2)), move(2, "b", "Left", "c")]))
        self.assertEqual(kinds(found), ["does not reverse"])
        self.assertIn("then Left goes to 'c'", found[0]["text"])

    def test_a_dead_end_needs_all_four_arrows(self):
        stuck = [move(i, "a", k, "a") for i, k in enumerate(graph.ARROWS)]
        self.assertEqual(kinds(graph.of_walk(walk(stuck))), ["dead end"])
        self.assertEqual(graph.of_walk(walk(stuck[:3])), [])

    def back(self, **trail):
        trail = dict(dict(opened="T: x", presses=1, left_app=False, to="a", screen="S", n=2), **trail)
        return kinds(graph.of_walk(walk([move(1, "a", "OK", spot("x", screen="T"), returns=trail), move(2, "x", "Back", "a")])))

    def test_back_returns_to_the_item_that_opened_the_screen(self):
        self.assertEqual(self.back(), [])
        self.assertEqual(self.back(to="b"), ["Back lands elsewhere"])
        self.assertEqual(self.back(to="b", screen="Home"), ["Back skips a level"])
        self.assertEqual(self.back(left_app=True), ["Back skips a level"])
        self.assertEqual(self.back(presses=2), ["Back needs several presses"])
        self.assertEqual(self.back(presses=2, keyboard=True), [])

    def test_an_item_no_key_reached_counts_only_after_a_complete_walk(self):
        moves = [move(1, "a", "Down", "b", reverse=dict(to="a", n=2))]
        self.assertEqual(kinds(graph.of_walk(walk(moves, seen=["b", "c"]))), ["not reached"])
        self.assertEqual(graph.of_walk(walk(moves, seen=["b", "c"], complete=False)), [])

    def test_path_takes_the_fewest_known_moves(self):
        edges = {"a": {"Down": "b", "Right": "d"}, "b": {"Down": "c"}, "d": {"Down": "e"}, "e": {"Down": "c"}}
        self.assertEqual(graph.path(edges, "a", {"c"}), [("Down", "b"), ("Down", "c")])
        self.assertIsNone(graph.path(edges, "c", {"a"}))


@unittest.skipUnless(sight, "needs Pillow")
class Pictures(unittest.TestCase):
    ROWS = [dict(id="", label=f"row {i}", b=[200, 200 + 100 * i, 600, 280 + 100 * i]) for i in range(3)]

    def screen(self, *lit, colour=(0xC8, 0xDD, 0xEB)):
        image = Image.new("RGB", SIZE, (0x15, 0x1C, 0x22))
        draw = ImageDraw.Draw(image)
        for box in lit:
            draw.rounded_rectangle([box[0], box[1], box[2] - 1, box[3] - 1], 12, fill=colour)
            draw.text((box[0] + 20, box[1] + 20), "synthetic row", fill=(0x17, 0x1C, 0x20), font_size=32)
        return image

    def focused(self, image):
        return [item["label"] if item else box for _, item, box in sight.focused(image, self.ROWS)]

    def test_the_filled_row_is_the_focus_in_either_style(self):
        for colour in sight.STYLES.values():
            self.assertEqual(self.focused(self.screen(self.ROWS[1]["b"], colour=colour)), ["row 1"])

    def test_no_fill_or_another_colour_is_no_focus(self):
        self.assertEqual(self.focused(self.screen()), [])
        self.assertEqual(self.focused(self.screen(self.ROWS[1]["b"], colour=(0x1D, 0x24, 0x2B))), [])

    def test_two_filled_rows_are_both_found(self):
        self.assertEqual(self.focused(self.screen(self.ROWS[0]["b"], self.ROWS[2]["b"])), ["row 0", "row 2"])

    def test_a_filled_area_without_an_item_is_found(self):
        found = self.focused(self.screen([1200, 600, 1600, 700]))
        self.assertEqual(len(found), 1)
        self.assertTrue(sight.holds([1180, 580, 1620, 720], found[0]))

    def test_an_item_that_a_panel_covers_is_not_the_focus(self):
        covered = dict(id="", label="covered", b=[300, 290, 420, 350])  # inside row 1, behind it
        found = sight.focused(self.screen(self.ROWS[1]["b"]), [covered] + self.ROWS)
        self.assertEqual([item["label"] for _, item, _ in found], ["row 1"])

    def test_a_line_across_the_focus_does_not_split_it(self):
        image = self.screen(self.ROWS[1]["b"])
        ImageDraw.Draw(image).rectangle([400, 0, 403, 1080], fill=(0x80, 0xB0, 0xD0))
        self.assertEqual(self.focused(image), ["row 1"])

    def test_an_item_with_a_cut_off_box_keeps_its_name_and_says_so(self):
        drawn = [1200, 600, 1600, 680]
        (_, item, box), = sight.focused(self.screen(drawn), self.ROWS + [dict(id="", label="cut", b=[1200, 600, 1240, 680])])
        self.assertEqual((item["label"], item["misplaced"], box), ("cut", True, drawn))

    def test_two_items_side_by_side_stay_two(self):
        left, right = [200, 600, 400, 680], [404, 600, 600, 680]  # as close as programs in the guide
        items = [dict(id="", label="left", b=left), dict(id="", label="right", b=right)]
        self.assertEqual([i["label"] for _, i, _ in sight.focused(self.screen(left, right), items)], ["left", "right"])

    def test_the_marked_node_speaks_for_an_item_of_several_nodes(self):
        row = dict(self.ROWS[1], id="row-x", label="named", selected=True)
        found = sight.focused(self.screen(row["b"]), [self.ROWS[1], row, dict(self.ROWS[1], label="wrapper")])
        self.assertEqual([item["label"] for _, item, _ in found], ["named"])

    def test_the_pale_fill_stands_out_and_the_blue_one_without_an_outline_does_not(self):
        box = self.ROWS[1]["b"]
        self.assertGreater(sight.contrast(self.screen(box), box), 9)
        self.assertLess(sight.contrast(self.screen(box, colour=sight.STYLES["blue"]), box), graph.CONTRAST)

    def test_same_sees_a_moved_focus_and_ignores_video(self):
        one, two = self.screen(self.ROWS[0]["b"]), self.screen(self.ROWS[1]["b"])
        self.assertTrue(sight.same(one, one.copy()))
        self.assertFalse(sight.same(one, two))
        self.assertTrue(sight.same(one, two, ignore=[[190, 190, 610, 390]]))


if __name__ == "__main__":
    unittest.main()
