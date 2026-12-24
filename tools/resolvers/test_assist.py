"""Synthetic tests only. All HTTP connections are replaced with fakes."""

import json
import unittest
from unittest.mock import Mock, patch

if __package__:
    from . import assist
else:
    import assist

URL = "http://127.0.0.1:8080/v1/chat/completions"
TEAMS = {"nba:north": "North", "nba:south": "South"}


def reply(content, finish="stop"):
    return json.dumps({"choices": [{
        "finish_reason": finish,
        "message": {"role": "assistant", "content": content},
    }]}).encode()


def run(transport, labels=None, teams=TEAMS, endpoint=URL, model="local"):
    return assist.suggest(["North"] if labels is None else labels, teams,
                          endpoint=endpoint, model=model, transport=transport)


class AssistTests(unittest.TestCase):
    def test_private_labels_omitted_without_renumbering(self):
        labels = ["https://private.invalid", "token secret", "user@example.invalid",
                  "user:pass", "a\nb", "é" * 65, "South HD", "Unknown"]
        transport = Mock(return_value=reply(
            '{"suggestions":[{"label":6,"team":"nba:south"},{"label":7,"team":null}]}'))
        self.assertEqual(run(transport, labels), {6: "nba:south"})
        url, body, timeout = transport.call_args.args
        self.assertEqual(url, URL)
        self.assertGreater(timeout, 0)
        request = json.loads(body)
        self.assertEqual(request["response_format"], {"type": "json_object"})
        self.assertEqual(json.loads(request["messages"][1]["content"]),
                         {"labels": {"6": "South HD", "7": "Unknown"}, "teams": TEAMS})

    def test_no_request(self):
        transport = Mock()
        for labels in ([], ["user=secret"], ["www.private.invalid"], ["\u202eNorth"]):
            self.assertEqual(run(transport, labels), {})
        self.assertEqual(run(transport, teams={}), {})
        for endpoint in ("", "https://127.0.0.1:80", "http://localhost:80",
                         "http://127.0.0.1:80@external.invalid", "http://[::1]:0",
                         URL + "?auth=test", URL + "#x", URL + "\n", URL + "/../admin",
                         "http://127.0.0.1:65536", "http://[::1].invalid:80"):
            with self.subTest(endpoint=endpoint), self.assertRaises(ValueError):
                run(transport, endpoint=endpoint)
        for kwargs in ({"labels": ["North"] * 129}, {"model": "bad\nmodel"},
                       {"teams": {"bad": "North"}}, {"teams": {"nba:n": "a" * 129}}):
            with self.assertRaises(ValueError):
                run(transport, **kwargs)
        transport.assert_not_called()

    def test_invalid_response_rejected_atomically(self):
        good = '{"label":0,"team":"nba:north"}'
        for bad in ('{"label":true,"team":null}', '{"label":1,"team":"nba:south"}',
                    '{"label":-1,"team":null}', '{"label":0,"team":"nba:unknown"}',
                    '{"label":0,"team":null,"tune":true}', good + ',' + good,
                    '{"label":0,"label":0,"team":null}', '{"label":0,"team":[]}'):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                run(Mock(return_value=reply('{"suggestions":[' + bad + ']}')))
        content = '{"suggestions":[]}'
        for raw in (reply(content, "length"), reply(content + " text"),
                    reply('{"suggestions":[],"save":true}'), reply("NaN"),
                    b'{"choices":[],"choices":[]}', b'\xff', b'[' * 2000,
                    reply(content) + b' ' * 65536):
            with self.assertRaises(ValueError):
                run(Mock(return_value=raw))
        self.assertEqual(run(Mock(return_value=reply(content))), {})

    def test_fixture_and_ambiguous_options(self):
        key = "fixture:generated:football:generated-league:123"
        transport = Mock(return_value=reply(json.dumps({
            "suggestions": [{"label": 0, "team": key}]})))
        self.assertEqual(run(transport, teams={key: "North"}), {0: key})
        self.assertEqual(run(transport, teams={key: "North", "nba:n": "NORTH"}), {})
        self.assertEqual(run(transport, labels=["North vs. South"]), {})
        self.assertEqual(transport.call_count, 2)

    def test_redacted_index_and_duplicate_index(self):
        first = '{"label":0,"team":null}'
        for second in (first, '{"label":1,"team":"nba:north"}'):
            raw = reply('{"suggestions":[' + first + ',' + second + ']}')
            with self.assertRaises(ValueError):
                run(Mock(return_value=raw), labels=["North", "token private", "South"])

    def test_late_response(self):
        with patch.object(assist.time, "monotonic", side_effect=[0, 100]):
            with self.assertRaises(ValueError):
                run(Mock(return_value=reply('{"suggestions":[]}')))

    def test_transport_failure(self):
        with self.assertRaisesRegex(ValueError, "^model request failed$"):
            run(Mock(side_effect=TimeoutError("sensitive")))

    @patch.object(assist.http.client, "HTTPConnection")
    def test_direct_post_and_close(self, factory):
        connection = factory.return_value
        response = connection.getresponse.return_value
        response.__enter__.return_value = response
        response.status = 302
        with self.assertRaises(ValueError):
            run(None)
        connection.request.assert_called_once()
        response.read.assert_not_called()
        connection.close.assert_called_once()
        response.status = 200
        response.read.return_value = reply('{"suggestions":[]}')
        self.assertEqual(run(None, endpoint="http://[::1]:8080"), {})
        self.assertEqual(factory.call_args.args, ("::1", 8080))
        self.assertEqual(connection.request.call_args.args[:2], ("POST", "/v1/chat/completions"))
        response.read.assert_called_once_with(65537)


if __name__ == "__main__":
    unittest.main()
