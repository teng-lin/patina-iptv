import android.app.UiAutomation;
import android.graphics.Rect;
import android.os.HandlerThread;
import android.os.Looper;
import android.view.accessibility.AccessibilityNodeInfo;
import java.lang.reflect.Method;
import org.json.JSONArray;
import org.json.JSONObject;

/**
 * Injects remote keys and one-finger paths with explicit event times.
 *   key NAME            short press (Down and Up queued together)
 *   hold NAME MS        Down, wait, Up; no repeats (remotes that send none)
 *   repeat NAME N MS    Down, N auto-repeats MS apart, Up
 *   touch HOLD_MS END_MS STEP_MS x,y x,y ...
 *                       Down at the first point, wait HOLD_MS, one Move per
 *                       further point STEP_MS apart, rest END_MS, Up.
 *                       END_MS 0 keeps the release velocity (a fling).
 * Repeat counts and times come from the arguments, not from process start-up,
 * so a replay sends the same stream every time. Several commands: separate with "/".
 * Commands come one line at a time on stdin and answer with one line; "dump"
 * answers with the active window's accessibility nodes as JSON, "tree" with the
 * same nodes and their focus flags, "still" once the screen has settled, and
 * "moved" with how much of the picture has changed since then.
 */
public final class Replay {
    static Object manager;
    static Method inject, uptime, keyCode, setKeySource, obtain, setSource;
    static java.lang.reflect.Constructor<?> keyEvent;

    static long now() throws Exception { return (Long) uptime.invoke(null); }

    static void send(Object event, int mode) throws Exception {
        if (!(Boolean) inject.invoke(manager, event, mode)) throw new IllegalStateException("injection rejected");
    }

    static void key(long down, long at, int action, int code, int repeat, int mode) throws Exception {
        Object e = keyEvent.newInstance(down, at, action, code, repeat);
        setKeySource.invoke(e, 0x101);
        send(e, mode);
    }

    static void motion(long down, long at, int action, float x, float y, int mode) throws Exception {
        Object e = obtain.invoke(null, down, at, action, x, y, 0);
        setSource.invoke(e, 0x1002);
        send(e, mode);
    }

    static void sleepUntil(long at) throws Exception {
        long left = at - now();
        if (left > 0) Thread.sleep(left);
    }

    static void run(java.util.List<String> a) throws Exception {
        String verb = a.get(0);
        if (verb.equals("touch")) {
            long hold = Long.parseLong(a.get(1)), end = Long.parseLong(a.get(2)), step = Long.parseLong(a.get(3));
            float x = 0, y = 0;
            long down = now(), at = down;
            for (int i = 4; i < a.size(); i++) {
                String[] p = a.get(i).split(",");
                x = Float.parseFloat(p[0]);
                y = Float.parseFloat(p[1]);
                if (i == 4) {
                    motion(down, down, 0, x, y, 0);
                    at = down + hold;
                } else {
                    at += step;
                    sleepUntil(at);
                    motion(down, at, 2, x, y, 0);
                }
            }
            at += end;
            sleepUntil(at);
            motion(down, Math.max(at, down + 1), 1, x, y, 2);
            return;
        }
        int code = (Integer) keyCode.invoke(null, "KEYCODE_" + a.get(1));
        if (code == 0) throw new IllegalArgumentException("unknown key " + a.get(1));
        long down = now();
        if (verb.equals("key")) {
            key(down, down, 0, code, 0, 0);
            key(down, down + 1, 1, code, 0, 2);
        } else if (verb.equals("hold")) {
            key(down, down, 0, code, 0, 2);
            Thread.sleep(Long.parseLong(a.get(2)));
            key(down, now(), 1, code, 0, 2);
        } else if (verb.equals("repeat")) {
            int count = Integer.parseInt(a.get(2));
            long gap = Long.parseLong(a.get(3));
            key(down, down, 0, code, 0, 0);
            for (int i = 1; i <= count; i++) {
                sleepUntil(down + gap * i);
                key(down, down + gap * i, 0, code, i, 0);
            }
            sleepUntil(down + gap * (count + 1));
            key(down, down + gap * (count + 1), 1, code, 0, 2);
        } else {
            throw new IllegalArgumentException(verb);
        }
    }

    static void walk(AccessibilityNodeInfo n, JSONArray out) throws Exception {
        if (n == null) return;
        if (n.isVisibleToUser()) walkOne(n, out);
        for (int i = 0; i < n.getChildCount(); i++) walk(n.getChild(i), out);
    }

    static void walkOne(AccessibilityNodeInfo n, JSONArray out) throws Exception {
        Rect b = new Rect();
        n.getBoundsInScreen(b);
        CharSequence label = n.getContentDescription() != null ? n.getContentDescription() : n.getText();
        String id = n.getViewIdResourceName();
        out.put(new JSONObject()
                .put("id", id == null ? "" : id).put("label", label == null ? "" : label.toString())
                .put("hint", n.getHintText() == null ? "" : n.getHintText().toString())
                .put("selected", n.isSelected()).put("click", n.isClickable()).put("long", n.isLongClickable())
                .put("package", String.valueOf(n.getPackageName()))
                .put("b", new JSONArray().put(b.left).put(b.top).put(b.right).put(b.bottom)));
    }

    /** As {@link #walk}, with what tells a focused node from one that only looks like it. */
    static void tree(AccessibilityNodeInfo n, JSONArray out) throws Exception {
        if (n == null) return;
        if (n.isVisibleToUser()) { // a hidden view can hold visible ones
            int at = out.length();
            walkOne(n, out);
            out.getJSONObject(at).put("focused", n.isFocused()).put("focusable", n.isFocusable())
                    .put("a11yFocused", n.isAccessibilityFocused()).put("class", String.valueOf(n.getClassName()));
        }
        for (int i = 0; i < n.getChildCount(); i++) tree(n.getChild(i), out);
    }

    static final int TILE = 40;

    /** When Android last reported a change in any window: content, focus, selection or a window itself. */
    static volatile long changedAt;

    /** The last picture {@link #still} saw. */
    static int[] settledOn;

    /** The share of the picture, in parts per 10,000, that differs from the one {@link #still} ended on. */
    static int moved(UiAutomation ui) {
        android.graphics.Bitmap shot = ui.takeScreenshot().copy(android.graphics.Bitmap.Config.ARGB_8888, false);
        int w = shot.getWidth(), h = shot.getHeight(), count = 0;
        int[] px = new int[w * h];
        shot.getPixels(px, 0, w, 0, 0, w, h);
        for (int i = 0; i < px.length; i += 5) {
            int a = px[i], b = settledOn[i];
            if (a != b && Math.abs((a >> 16 & 255) - (b >> 16 & 255)) + Math.abs((a >> 8 & 255) - (b >> 8 & 255)) + Math.abs((a & 255) - (b & 255)) > 12) count++;
        }
        return (int) (count * 50000L / px.length);
    }

    /** The bounds of the first visible node with this ID, or null. */
    static Rect named(AccessibilityNodeInfo n, String id) {
        if (n == null) return null;
        String own = n.getViewIdResourceName();
        if (own != null && own.endsWith(id) && n.isVisibleToUser()) {
            Rect b = new Rect();
            n.getBoundsInScreen(b);
            return b;
        }
        for (int i = 0; i < n.getChildCount(); i++) {
            Rect found = named(n.getChild(i), id);
            if (found != null) return found;
        }
        return null;
    }

    /**
     * Waits until the picture has not changed and Android has reported no change for QUIET ms. A tile that goes on
     * changing in most samples for two seconds is video: it no longer counts, and its bounds are reported. The app's
     * video view counts as one tile, because a moving shape in it touches other tiles all the time. Reports that
     * change nothing on the picture for two seconds do not count either. LIMIT ms ends the wait.
     */
    static JSONObject still(UiAutomation ui, long quiet, long limit) throws Exception {
        long began = now(), tilesAt = began;
        int[] last = null, px = null;
        java.util.ArrayDeque<boolean[]> recent = new java.util.ArrayDeque<>();
        java.util.ArrayDeque<Long> times = new java.util.ArrayDeque<>();
        int columns = 0, rows = 0, samples = 0;
        Rect player = null;
        long lookedAt = began;
        while (true) {
            android.graphics.Bitmap shot = ui.takeScreenshot();
            if (shot == null) throw new IllegalStateException("no screenshot");
            shot = shot.copy(android.graphics.Bitmap.Config.ARGB_8888, false);
            int w = shot.getWidth(), h = shot.getHeight();
            columns = (w + TILE - 1) / TILE;
            rows = (h + TILE - 1) / TILE;
            px = new int[w * h];
            shot.getPixels(px, 0, w, 0, 0, w, h);
            long at = now();
            samples++;
            boolean[] changed = new boolean[columns * rows];
            if (last != null) {
                for (int y = 0; y < h; y += 2)
                    for (int x = 0; x < w; x += 2) {
                        int a = px[y * w + x], b = last[y * w + x];
                        if (a != b && Math.abs((a >> 16 & 255) - (b >> 16 & 255)) + Math.abs((a >> 8 & 255) - (b >> 8 & 255))
                                + Math.abs((a & 255) - (b & 255)) > 12) changed[y / TILE * columns + x / TILE] = true;
                    }
            }
            last = px;
            recent.add(changed);
            times.add(at);
            while (at - times.peek() > 2000) {
                times.poll();
                recent.poll();
            }
            if (at - lookedAt >= 1500) { // still changing: is it the video?
                player = named(ui.getRootInActiveWindow(), "video-player");
                lookedAt = now();
            }
            boolean[] inside = new boolean[columns * rows];
            int busy = 0;
            if (player != null) {
                for (int i = 0; i < inside.length; i++)
                    inside[i] = Rect.intersects(player, new Rect(i % columns * TILE, i / columns * TILE, (i % columns + 1) * TILE, (i / columns + 1) * TILE));
                for (boolean[] sample : recent) {
                    boolean any = false;
                    for (int i = 0; i < sample.length && sample.length == inside.length; i++) any |= inside[i] && sample[i];
                    if (any) busy++;
                }
            }
            boolean playing = recent.size() >= 5 && at - times.peek() >= 1500 && busy * 10 >= recent.size() * 6;
            int left = columns, top = rows, right = -1, bottom = -1;
            for (int i = 0; i < changed.length; i++) {
                int count = 0;
                for (boolean[] sample : recent) if (sample[i]) count++;
                boolean live = recent.size() >= 5 && at - times.peek() >= 1500 && count * 10 >= recent.size() * 6 || playing && inside[i];
                if (live) {
                    left = Math.min(left, i % columns);
                    right = Math.max(right, i % columns);
                    top = Math.min(top, i / columns);
                    bottom = Math.max(bottom, i / columns);
                } else if (changed[i]) {
                    tilesAt = at;
                }
            }
            settledOn = px;
            boolean settled = samples > 2 && at - tilesAt >= quiet && (at - changedAt >= quiet || at - tilesAt >= 2000);
            if (settled || at - began >= limit) {
                JSONArray live = new JSONArray();
                if (right >= 0) live.put(left * TILE).put(top * TILE).put(Math.min(w, (right + 1) * TILE)).put(Math.min(h, (bottom + 1) * TILE));
                return new JSONObject().put("settled", settled).put("ms", at - began).put("samples", samples).put("video", live);
            }
        }
    }

    /** Bounds of the pixels within 3 of the colour: the focus highlight, whichever renderer drew it. */
    static JSONArray highlight(UiAutomation ui, int r, int g, int b) {
        android.graphics.Bitmap shot = ui.takeScreenshot().copy(android.graphics.Bitmap.Config.ARGB_8888, false);
        int w = shot.getWidth(), h = shot.getHeight();
        int[] px = new int[w * h], inRow = new int[h], inColumn = new int[w];
        shot.getPixels(px, 0, w, 0, 0, w, h);
        for (int i = 0; i < px.length; i++) {
            int p = px[i];
            if (Math.abs((p >> 16 & 255) - r) <= 3 && Math.abs((p >> 8 & 255) - g) <= 3 && Math.abs((p & 255) - b) <= 3) {
                inRow[i / w]++;
                inColumn[i % w]++;
            }
        }
        JSONArray out = new JSONArray();
        int left = 0, top = 0, right = w - 1, bottom = h - 1;
        while (top < h && inRow[top] < 40) top++; // text and icons are thinner
        if (top == h) return out;
        while (inRow[bottom] < 40) bottom--;
        while (left < w && inColumn[left] < 20) left++;
        if (left == w) return out;
        while (inColumn[right] < 20) right--;
        return out.put(left).put(top).put(right + 1).put(bottom + 1);
    }

    /** The connection the uiautomator command makes, kept open. */
    static UiAutomation connect() throws Exception {
        HandlerThread thread = new HandlerThread("w336-ui");
        thread.start();
        Object connection = Class.forName("android.app.UiAutomationConnection").getConstructor().newInstance();
        UiAutomation ui = UiAutomation.class
                .getConstructor(Looper.class, Class.forName("android.app.IUiAutomationConnection"))
                .newInstance(thread.getLooper(), connection);
        UiAutomation.class.getMethod("connect", int.class).invoke(ui, 1); // do not suppress other services
        android.accessibilityservice.AccessibilityServiceInfo info = ui.getServiceInfo();
        info.flags |= 0x10; // report view IDs
        ui.setServiceInfo(info);
        return ui;
    }

    public static void main(String[] args) throws Exception {
        Class<?> managerClass = Class.forName("android.hardware.input.InputManagerGlobal");
        manager = managerClass.getMethod("getInstance").invoke(null);
        inject = managerClass.getMethod("injectInputEvent", Class.forName("android.view.InputEvent"), int.class);
        uptime = Class.forName("android.os.SystemClock").getMethod("uptimeMillis");
        Class<?> k = Class.forName("android.view.KeyEvent"), m = Class.forName("android.view.MotionEvent");
        keyCode = k.getMethod("keyCodeFromString", String.class);
        setKeySource = k.getMethod("setSource", int.class);
        keyEvent = k.getConstructor(long.class, long.class, int.class, int.class, int.class);
        obtain = m.getMethod("obtain", long.class, long.class, int.class, float.class, float.class, int.class);
        setSource = m.getMethod("setSource", int.class);
        Looper.prepareMainLooper();
        UiAutomation ui = connect();
        ui.setOnAccessibilityEventListener(event -> {
            // Announcements and scroll positions are not changes of the screen by themselves.
            if ((event.getEventType() & (0x800 | 0x20 | 0x400000 | 0x4 | 0x8)) != 0)
                changedAt = android.os.SystemClock.uptimeMillis();
        });
        System.out.println("ready");
        java.io.BufferedReader in = new java.io.BufferedReader(new java.io.InputStreamReader(System.in));
        for (String line; (line = in.readLine()) != null; ) {
            try {
                if (line.equals("dump")) {
                    JSONArray out = new JSONArray();
                    Method clear = UiAutomation.class.getMethod("clearCache");
                    clear.invoke(ui); // never answer from an older tree
                    walk(ui.getRootInActiveWindow(), out);
                    System.out.println(out);
                    continue;
                }
                if (line.equals("tree")) {
                    JSONArray out = new JSONArray();
                    UiAutomation.class.getMethod("clearCache").invoke(ui);
                    tree(ui.getRootInActiveWindow(), out);
                    System.out.println(out);
                    continue;
                }
                if (line.equals("moved")) {
                    System.out.println(moved(ui));
                    continue;
                }
                if (line.startsWith("still ")) {
                    String[] c = line.split(" ");
                    System.out.println(still(ui, Long.parseLong(c[1]), Long.parseLong(c[2])));
                    continue;
                }
                if (line.startsWith("highlight ")) {
                    String[] c = line.split(" ");
                    System.out.println(highlight(ui, Integer.parseInt(c[1]), Integer.parseInt(c[2]), Integer.parseInt(c[3])));
                    continue;
                }
                for (String part : line.split(" / ")) run(java.util.Arrays.asList(part.trim().split(" +")));
                System.out.println("ok");
            } catch (Throwable e) {
                System.out.println("error " + String.valueOf(e.getCause() == null ? e : e.getCause()).replace('\n', ' '));
            }
        }
        System.exit(0);
    }
}
