import { append, bindProp, each, element, insert, prop, ref, spread, text } from "nsh:rt";
import { PanResponder, cleanup, computed, effect, pixelRatio, platform, reduceMotion, signal, untracked, windowSize } from "nsh";

//#region patina-sdk/theme.ts
const defaults = {
	radius: 8,
	gap: 8,
	inset: 16,
	bodySize: 16,
	titleSize: 24,
	target: 48,
	motionMs: 0
};
const colors = [
	"background",
	"text",
	"muted",
	"accent",
	"onAccent",
	"surface",
	"border",
	"hover",
	"pressed",
	"danger"
];
function opaque(value) {
	return typeof value === "string" && /^#(?:[\da-f]{3}|[\da-f]{6})$/i.test(value);
}
function channel(hex, index) {
	const pair = hex.length === 4 ? hex[index + 1].repeat(2) : hex.slice(1 + 2 * index, 3 + 2 * index);
	return parseInt(pair, 16);
}
function luminance(hex) {
	function linear(index) {
		const c = channel(hex, index) / 255;
		return c <= .04045 ? c / 12.92 : ((c + .055) / 1.055) ** 2.4;
	}
	return .2126 * linear(0) + .7152 * linear(1) + .0722 * linear(2);
}
function contrast(a, b) {
	const x = luminance(a) + .05;
	const y = luminance(b) + .05;
	return Math.max(x, y) / Math.min(x, y);
}
function mix(from, to, amount) {
	return "#" + [
		0,
		1,
		2
	].map((i) => {
		const value = channel(from, i) * (1 - amount) + channel(to, i) * amount;
		return Math.round(value).toString(16).padStart(2, "0");
	}).join("");
}
function ink(background) {
	return contrast(background, "#000") >= contrast(background, "#fff") ? "#000000" : "#ffffff";
}
function readable(color, background, minimum = 4.5) {
	if (contrast(color, background) >= minimum) return color;
	const end = ink(background);
	for (let step = 1; step < 16; step++) {
		const candidate = mix(color, end, step / 16);
		if (contrast(candidate, background) >= minimum) return candidate;
	}
	return end;
}
function inRange(value, low, high) {
	return typeof value === "number" && Number.isFinite(value) && value >= low && value <= high;
}
function validSizes(t) {
	return inRange(t.radius, 0, 128) && inRange(t.gap, 0, 128) && inRange(t.inset, 0, 256) && inRange(t.bodySize, 14, 64) && inRange(t.titleSize, t.bodySize, 128) && inRange(t.target, 48, 256) && inRange(t.motionMs, 0, 1e3);
}
function legible(t, fill) {
	return contrast(t.text, fill) >= 4.5 && contrast(t.muted, fill) >= 4.5 && contrast(t.danger, fill) >= 4.5 && contrast(t.border, fill) >= 3 && contrast(t.accent, fill) >= 3;
}
function complete(t) {
	if (!colors.every((key) => opaque(t[key])) || !validSizes(t)) return false;
	const theme = t;
	return contrast(theme.onAccent, theme.accent) >= 4.5 && [
		theme.background,
		theme.surface,
		theme.hover,
		theme.pressed
	].every((fill) => legible(theme, fill));
}
function derive(palette, overrides) {
	function color(key, fallback) {
		const value = overrides[key];
		return opaque(value) ? value : fallback;
	}
	function base(key, fallback) {
		return color(key, opaque(palette[key]) ? palette[key] : fallback);
	}
	const background = base("background", "#101010");
	const text = readable(base("text", ink(background)), background);
	const accent = readable(base("accent", text), background, 3);
	const theme = {
		background,
		text,
		accent,
		muted: readable(base("muted", mix(background, text, .7)), background),
		onAccent: readable(color("onAccent", ink(accent)), accent),
		danger: readable(color("danger", readable("#e34242", background, 6)), background),
		border: readable(color("border", mix(background, text, .5)), background, 3),
		surface: background,
		hover: background,
		pressed: background,
		...defaults
	};
	let range = .16;
	while (range > .005 && !legible(theme, mix(background, text, range))) range /= 2;
	for (const [key, amount] of [
		["surface", .3],
		["hover", .65],
		["pressed", 1]
	]) {
		const value = overrides[key];
		if (opaque(value) && legible(theme, value)) theme[key] = value;
		else {
			const fill = mix(background, text, amount * range);
			if (legible(theme, fill)) theme[key] = fill;
		}
	}
	const sizes = { ...defaults };
	for (const key of Object.keys(defaults)) {
		const value = overrides[key];
		if (value !== void 0) sizes[key] = value;
	}
	if (overrides.titleSize === void 0 && typeof sizes.bodySize === "number" && sizes.bodySize > sizes.titleSize) sizes.titleSize = sizes.bodySize;
	return validSizes(sizes) ? {
		...theme,
		...sizes
	} : theme;
}
function copyTokens(source) {
	const { background, text, muted, accent, onAccent, surface, border, hover, pressed, danger, radius, gap, inset, bodySize, titleSize, target, motionMs } = source;
	return {
		background,
		text,
		muted,
		accent,
		onAccent,
		surface,
		border,
		hover,
		pressed,
		danger,
		radius,
		gap,
		inset,
		bodySize,
		titleSize,
		target,
		motionMs
	};
}
/**
* Create once per mount. Read the result in reactive bindings. Opaque #RGB
* and #RRGGBB only. Inherit ignores tokens. Extend derives dependent colors
* again. Replacement is atomic and falls back to inheritance on any error.
* Sizes are logical points. Motion is opt-in and respects system settings.
*/
function createTheme(read, options) {
	const palette = computed((previous) => {
		const { background, text, muted, accent } = read();
		return previous && previous.background === background && previous.text === text && previous.muted === muted && previous.accent === accent ? previous : {
			background,
			text,
			muted,
			accent
		};
	});
	return computed((previous) => {
		const config = options?.();
		const mode = config?.mode;
		const tokens = mode === "extend" || mode === "replace" ? copyTokens(config?.tokens ?? {}) : {};
		const theme = mode === "replace" && complete(tokens) ? tokens : derive(palette(), mode === "extend" ? tokens : {});
		const result = theme.motionMs && reduceMotion() ? {
			...theme,
			motionMs: 0
		} : theme;
		if (previous && Object.keys(result).every((k) => previous[k] === result[k])) return previous;
		return Object.freeze(result);
	});
}

//#endregion
//#region patina-sdk/input.ts
function defaultOwner() {
	return platform.idiom === "phone" || platform.idiom === "pad" ? "native" : "guide";
}
/**
* Mount once per guide lease. Bind scrollable={input.scrollable()} on Scroll
* and onWheel={input.wheel()} on its inner rows View. A listener on Scroll
* itself or above it is only an observer. Keep panActivation off this View.
* Use cancel on external interruption. Never replay a stamped command.
*/
function createGuideInput(read, owner = defaultOwner) {
	let live = true;
	let carry = 0;
	let last = 0;
	let units;
	let axis;
	const route = computed(() => {
		const f = read();
		return f.covered || f.columnsOpen || !f.rows.length || f.emptyMessage ? "blocked" : owner();
	});
	function cancel() {
		carry = 0;
	}
	const context = computed(() => {
		const f = read();
		return [
			route(),
			f.keys,
			f.timeline,
			f.compact,
			f.listFocus,
			f.columnsWidth,
			f.groups.label
		].join("/");
	});
	effect(() => {
		context();
		cancel();
	});
	effect(() => {
		const f = read();
		if (!carry) return;
		const row = carry > 0 ? f.rowDown : f.rowUp;
		const page = carry > 0 ? f.rowsDown : f.rowsUp;
		const time = carry > 0 ? f.later : f.earlier;
		if (axis === "time" && !time || axis === "row" && !row || axis === "page" && (row || !page)) cancel();
	});
	cleanup(() => {
		live = false;
		cancel();
	});
	function handle(e) {
		const { x, y } = e.delta;
		if (e.modifiers.control || e.modifiers.platform || !Number.isFinite(x) || !Number.isFinite(y)) return cancel();
		const horizontal = e.modifiers.shift || Math.abs(x) > Math.abs(y);
		const distance = horizontal && x ? x : y;
		if (!distance) return;
		const f = read();
		const row = distance > 0 ? f.rowDown : f.rowUp;
		const next = horizontal ? distance > 0 ? f.later : f.earlier : row ?? (distance > 0 ? f.rowsDown : f.rowsUp);
		if (!next) return cancel();
		const kind = horizontal ? "time" : row ? "row" : "page";
		const now = Date.now();
		if (now < last || now - last > 220 || axis !== kind || units !== e.deltaMode || carry * distance < 0) cancel();
		last = now;
		axis = kind;
		units = e.deltaMode;
		const unit = units === "lines" ? 1 : horizontal ? 50 : 28;
		const total = carry + distance;
		const steps = Math.trunc(total / unit);
		carry = total % unit;
		if (!steps) return;
		const move = f.wheelRows;
		if (kind === "row" && typeof move === "function") move(Math.max(-9, Math.min(9, steps)));
		else next();
	}
	const wheel = computed(() => {
		context();
		if (route() !== "guide") return void 0;
		const listener = (event) => {
			if (live && wheel() === listener) handle(event);
		};
		return listener;
	});
	return Object.freeze({
		wheel,
		scrollable: () => live && route() === "native",
		cancel
	});
}

//#endregion
//#region patina-sdk/virtual.tsx
const EMPTY_RANGE = Object.freeze({
	start: -1,
	end: -1,
	count: 0
});

//#endregion
//#region patina-sdk/rows.ts
/**
* Keeps each identified row's visual view key across slides and hands a leaving
* row's key to an entering row. Create once per mounted page or virtualized
* slice. Returned keys are always distinct integers in [0, ids.length).
*
* Missing (null/undefined/""), or duplicated ids in a frame receive no identity
* and deterministically take free view slots. Passing `covered = true` (or
* calling `reset()`) retires all held identities.
*/
function recycledKeys() {
	let held = /* @__PURE__ */ new Map();
	const assign = ((ids, covered = false) => {
		if (covered || ids.length === 0) {
			held.clear();
			return ids.map((_, index) => index);
		}
		const counts = /* @__PURE__ */ new Map();
		for (const id of ids) if (id != null && id !== "") counts.set(id, (counts.get(id) ?? 0) + 1);
		const known = (id) => id != null && id !== "" && counts.get(id) === 1;
		const next = /* @__PURE__ */ new Map();
		const taken = /* @__PURE__ */ new Set();
		for (const id of ids) {
			const view = known(id) ? held.get(id) : void 0;
			if (view !== void 0 && view < ids.length) {
				next.set(id, view);
				taken.add(view);
			}
		}
		let free = 0;
		const keys = ids.map((id) => {
			const kept = known(id) ? next.get(id) : void 0;
			if (kept !== void 0) return kept;
			while (taken.has(free)) free++;
			taken.add(free);
			if (known(id)) next.set(id, free);
			return free;
		});
		held = next;
		return keys;
	});
	assign.reset = () => {
		held.clear();
	};
	return assign;
}

//#endregion
//#region Plugin.tsx
const onChannelName = (f) => !!f.channelFocus;
function gJoin(parts, separator = "  ·  ") {
	return parts.filter(Boolean).join(separator);
}
function gListing(row) {
	return row?.state === "title" && row.title ? row : {
		title: "",
		timeSpan: "",
		live: false
	};
}
const behindDrawer = (f) => f.columnsOpen && !f.columnsWidth;
const idle = () => {};
const hostRow = /* @__PURE__ */ new WeakMap();
const quietRow = (row, hush) => {
	const quiet = {
		...row,
		select: hush(row.select),
		menu: hush(row.menu)
	};
	hostRow.set(quiet, row);
	return quiet;
};
function quietGuide(f) {
	const hush = (run) => run && idle;
	const calm = (c) => ({
		...c,
		run: hush(c.run)
	});
	const maybe = (c) => c && calm(c);
	return {
		...f,
		pageRoute: hush(f.pageRoute),
		toggleLayout: hush(f.toggleLayout),
		switchPage: hush(f.switchPage),
		home: hush(f.home),
		openRail: hush(f.openRail),
		closeColumns: hush(f.closeColumns),
		rowUp: hush(f.rowUp),
		rowDown: hush(f.rowDown),
		rowsUp: hush(f.rowsUp),
		rowsDown: hush(f.rowsDown),
		earlier: hush(f.earlier),
		later: hush(f.later),
		navigation: f.navigation?.map((item) => ({
			...item,
			run: idle
		})),
		addPlaylist: maybe(f.addPlaylist),
		favorites: maybe(f.favorites),
		allChannels: maybe(f.allChannels),
		emptyAction: calm(f.emptyAction),
		menu: calm(f.menu),
		now: calm(f.now),
		groups: calm(f.groups),
		preview: {
			...f.preview,
			open: hush(f.preview.open)
		},
		rows: f.rows.map((row) => quietRow(row, hush))
	};
}
function routeButton(read, offer, draw) {
	const run = computed(() => {
		const f = read(), offered = offer(f);
		return offered && (f.pageRoute ?? offered);
	});
	return each(() => run() ? [run()] : [], (command) => untracked(() => draw(command(), () => read().keys)), (command) => command);
}
const panned = {
	x: 0,
	y: 0,
	moved: false
};
const panWatch = {
	onTouchStartCapture: (e) => {
		if (e.touches.length === 1) Object.assign(panned, {
			x: e.pageX,
			y: e.pageY,
			moved: false
		});
	},
	onTouchMoveCapture: (e) => {
		if (Math.hypot(e.pageX - panned.x, e.pageY - panned.y) > 10) panned.moved = true;
	}
};
const unlessPanned = (run) => run && ((e) => {
	if (!panned.moved || !e.clickCount) run();
});
const gInk = "#000000";
const gSurface = "#19191C";
const gText = "#FFFFFF";
const gMuted = "#B4B4BE";
const gLive = "#FF4D5E";
const backSize = 48;
const backLeft = 20;
const backTop = 16;
const channelWidth = 106;
const menuWidth = 44;
const columnGap = 6;
const rowGap = 6;
const stationWidth = (wide) => wide ? channelWidth : 82;
const rowHeight = (wide) => wide ? 64 : 72;
const nowColor = "#FF4767";
function timelineTheme(wide) {
	return createTheme(() => ({
		background: "#101015",
		text: gText,
		muted: "#C1C1CF",
		accent: gText
	}), () => ({
		mode: "extend",
		tokens: {
			onAccent: gInk,
			surface: "#252530",
			gap: wide ? 10 : 6,
			bodySize: wide ? 16 : 14
		}
	}));
}
const tones = [
	"#184959",
	"#4A365D",
	"#883E42",
	"#284574",
	"#255A50",
	"#87512B"
];
const mFill = {
	position: "absolute",
	top: 0,
	right: 0,
	bottom: 0,
	left: 0
};
const shelfGap = 16;
function gReveal(focused) {
	if (!focused) return {};
	let node = null;
	return {
		ref: (current) => {
			node = current;
		},
		onLayout: () => {
			node?.reveal({
				horizontal: "nearest",
				vertical: "nearest",
				animated: false
			});
			node = null;
		}
	};
}
function gPill(id, label, run, state, name = label, inset = 13, keys) {
	if (!label) return null;
	const { focused = false, selected = false, destructive = false } = state ?? {};
	const white = focused;
	const reveal = gReveal(focused);
	return (() => {
		const __nsh_hv0 = element("view");
		prop(__nsh_hv0, "testID", id);
		prop(__nsh_hv0, "accessible", true);
		prop(__nsh_hv0, "role", "button");
		prop(__nsh_hv0, "accessibilityLabel", name);
		prop(__nsh_hv0, "accessibilityState", {
			disabled: !run,
			selected
		});
		bindProp(__nsh_hv0, "hoverStyle", () => run ? { opacity: keys?.() ? 1 : .77 } : void 0);
		prop(__nsh_hv0, "onPress", run);
		((__nsh_ho, __nsh_hk) => ref(__nsh_ho[__nsh_hk], __nsh_hv0) || (__nsh_ho[__nsh_hk] = __nsh_hv0))(reveal, "ref");
		bindProp(__nsh_hv0, "onLayout", () => reveal.onLayout);
		prop(__nsh_hv0, "style", {
			minHeight: 44,
			minWidth: 44,
			maxWidth: 260,
			flexShrink: 0,
			paddingHorizontal: inset,
			borderRadius: 22,
			alignItems: "center",
			justifyContent: "center",
			backgroundColor: white ? gText : selected ? "#42383E" : gSurface
		});
		const __nsh_hv1 = element("text");
		prop(__nsh_hv1, "style", {
			color: white ? gInk : destructive ? gLive : run ? gText : gMuted,
			fontSize: 15,
			fontWeight: "600",
			numberOfLines: 1,
			textOverflow: "ellipsis"
		});
		insert(__nsh_hv1, label);
		append(__nsh_hv0, __nsh_hv1);
		return __nsh_hv0;
	})();
}
function gControl(id, control, fallback, suffix = "") {
	const label = control.label || (control.run ? fallback : "");
	return gPill(id, label && label + suffix, control.run, control, label);
}
function gStep(id, label, run, name = label) {
	return run ? gPill(id, label, run, void 0, name) : null;
}
function backChevron(id, run) {
	return run ? (() => {
		const __nsh_hv2 = element("view");
		prop(__nsh_hv2, "testID", id);
		prop(__nsh_hv2, "accessible", true);
		prop(__nsh_hv2, "role", "button");
		prop(__nsh_hv2, "accessibilityLabel", "Back");
		prop(__nsh_hv2, "onPress", run);
		prop(__nsh_hv2, "hoverStyle", { opacity: .84 });
		prop(__nsh_hv2, "style", {
			width: backSize,
			height: backSize,
			flexShrink: 0,
			borderRadius: backSize / 2,
			backgroundColor: "#19191CE0",
			alignItems: "center",
			justifyContent: "center"
		});
		const __nsh_hv3 = element("text");
		prop(__nsh_hv3, "style", {
			color: gText,
			fontSize: 30,
			lineHeight: 34,
			fontWeight: "600"
		});
		const __nsh_hv4 = text("‹");
		append(__nsh_hv3, __nsh_hv4);
		append(__nsh_hv2, __nsh_hv3);
		return __nsh_hv2;
	})() : null;
}
function gLine(text, size = 13, color = gMuted) {
	return text ? (() => {
		const __nsh_hv5 = element("text");
		prop(__nsh_hv5, "style", {
			color,
			fontSize: size,
			numberOfLines: 1,
			textOverflow: "ellipsis"
		});
		insert(__nsh_hv5, text);
		return __nsh_hv5;
	})() : null;
}
function gTile(row, width, height) {
	return (() => {
		const __nsh_hv6 = element("view");
		prop(__nsh_hv6, "style", {
			width,
			height,
			flexShrink: 0,
			overflow: "hidden",
			borderRadius: 10,
			alignItems: "center",
			justifyContent: "center",
			backgroundColor: "#272832",
			paddingHorizontal: 4
		});
		const __nsh_hv7 = element("view");
		bindProp(__nsh_hv7, "style", () => ({
			width: width - 8,
			height: Math.max(18, height - 23),
			overflow: "hidden",
			borderRadius: 6,
			pointerEvents: "none"
		}));
		insert(__nsh_hv7, () => row.logo?.());
		const __nsh_hv8 = element("text");
		prop(__nsh_hv8, "style", {
			color: gText,
			textAlign: "center",
			fontSize: width < 96 ? 11 : 13,
			fontWeight: "700",
			numberOfLines: 1,
			textOverflow: "ellipsis"
		});
		insert(__nsh_hv8, () => row.channel);
		append(__nsh_hv6, __nsh_hv7);
		append(__nsh_hv6, __nsh_hv8);
		insert(__nsh_hv6, () => row.playing ? (() => {
			const __nsh_hv9 = element("view");
			prop(__nsh_hv9, "style", {
				position: "absolute",
				top: 4,
				right: 4,
				backgroundColor: "#E62C53",
				borderRadius: 8,
				paddingHorizontal: 6,
				paddingVertical: 2
			});
			insert(__nsh_hv9, () => gLine("▶", 10, gText));
			return __nsh_hv9;
		})() : null);
		return __nsh_hv6;
	})();
}
function compactTab(id, label, icon, run, focused, selected = false) {
	const reveal = gReveal(focused);
	const color = focused ? gInk : selected ? gLive : gText;
	return (() => {
		const __nsh_hv10 = element("view");
		prop(__nsh_hv10, "testID", id);
		prop(__nsh_hv10, "accessible", true);
		prop(__nsh_hv10, "role", "tab");
		prop(__nsh_hv10, "accessibilityLabel", label);
		prop(__nsh_hv10, "accessibilityState", {
			selected,
			disabled: !run
		});
		prop(__nsh_hv10, "onPress", run);
		((__nsh_ho, __nsh_hk) => ref(__nsh_ho[__nsh_hk], __nsh_hv10) || (__nsh_ho[__nsh_hk] = __nsh_hv10))(reveal, "ref");
		bindProp(__nsh_hv10, "onLayout", () => reveal.onLayout);
		prop(__nsh_hv10, "hoverStyle", run ? { opacity: .8 } : void 0);
		prop(__nsh_hv10, "style", {
			minWidth: 76,
			maxWidth: 140,
			height: 58,
			paddingHorizontal: 10,
			gap: 3,
			backgroundColor: focused ? gText : "transparent",
			borderRadius: 18,
			alignItems: "center",
			justifyContent: "center"
		});
		const __nsh_hv11 = element("view");
		prop(__nsh_hv11, "testID", focused ? "uhf-nav-focus" : void 0);
		insert(__nsh_hv11, () => gLine(label, 13, color));
		append(__nsh_hv10, __nsh_hv11);
		insert(__nsh_hv10, () => typeof icon === "string" ? gLine(icon, 20, color) : icon, __nsh_hv11);
		return __nsh_hv10;
	})();
}
function offerHit(id, run, name, radius, state, role = "button") {
	return each(() => [run()], (item) => {
		const offered = item();
		let live = true;
		cleanup(() => {
			live = false;
		});
		return (() => {
			const __nsh_hv12 = element("view");
			prop(__nsh_hv12, "testID", id);
			prop(__nsh_hv12, "accessible", true);
			prop(__nsh_hv12, "role", role);
			bindProp(__nsh_hv12, "accessibilityLabel", () => name());
			bindProp(__nsh_hv12, "accessibilityState", () => state?.());
			bindProp(__nsh_hv12, "onPress", () => offered ? () => {
				if (live && run() === offered) offered();
			} : void 0);
			prop(__nsh_hv12, "style", {
				position: "absolute",
				left: 0,
				right: 0,
				top: 0,
				bottom: 0,
				borderRadius: radius
			});
			return __nsh_hv12;
		})();
	}, (command) => command);
}
function livePill(p) {
	const label = computed(p.label);
	const name = computed(p.name ?? p.label);
	const enabled = computed(() => !!p.run());
	const focused = computed(() => !!p.state?.()?.focused);
	const selected = computed(() => !!p.state?.()?.selected);
	const destructive = computed(() => !!p.state?.()?.destructive);
	const shown = computed(() => !!label() && (!p.step || enabled()));
	let node = null;
	let laidOut = false;
	const reveal = () => {
		if (focused() && laidOut) node?.reveal({
			horizontal: "nearest",
			vertical: "nearest",
			animated: false
		});
	};
	effect(reveal);
	return () => shown() ? (() => {
		const __nsh_hv13 = element("view");
		prop(__nsh_hv13, "ref", (v) => {
			node = v;
			if (!v) laidOut = false;
		});
		prop(__nsh_hv13, "onLayout", () => {
			laidOut = true;
			reveal();
		});
		bindProp(__nsh_hv13, "hoverStyle", () => enabled() ? { opacity: p.keys() ? 1 : .77 } : void 0);
		bindProp(__nsh_hv13, "style", () => ({
			minHeight: 44,
			minWidth: 44,
			maxWidth: 260,
			flexShrink: 0,
			paddingHorizontal: 13,
			borderRadius: 22,
			alignItems: "center",
			justifyContent: "center",
			backgroundColor: focused() ? gText : selected() ? "#42383E" : gSurface
		}));
		const __nsh_hv14 = element("text");
		prop(__nsh_hv14, "accessibilityElementsHidden", true);
		bindProp(__nsh_hv14, "style", () => ({
			color: focused() ? gInk : destructive() ? gLive : enabled() ? gText : gMuted,
			fontSize: 15,
			fontWeight: "600",
			numberOfLines: 1,
			textOverflow: "ellipsis"
		}));
		insert(__nsh_hv14, () => label());
		append(__nsh_hv13, __nsh_hv14);
		insert(__nsh_hv13, () => offerHit(p.id, p.run, name, 22, () => ({
			disabled: !enabled(),
			selected: selected()
		})));
		return __nsh_hv13;
	})() : null;
}
function liveControl(keys, id, control, fallback, needsRun = false) {
	const run = () => control()?.run;
	return livePill({
		keys,
		id,
		run,
		state: control,
		step: needsRun,
		label: () => control()?.label || (run() ? fallback : "")
	});
}
function gHash(text) {
	let hash = 7;
	for (let i = 0; i < text.length; i++) hash = hash * 31 + text.charCodeAt(i) >>> 0;
	return (hash ^ hash >>> 13) >>> 0;
}
function gSummary(read, wide, beside) {
	const current = computed(() => read().rows.find((row) => row.focused));
	const listing = () => gListing(current());
	const short = !beside || windowSize().height < 590;
	const size = short ? 21 : wide ? 29 : 23;
	return (() => {
		const __nsh_hv15 = element("view");
		prop(__nsh_hv15, "style", {
			height: short ? 108 : 168,
			flexShrink: 0,
			overflow: "hidden",
			justifyContent: "center",
			gap: 5
		});
		const __nsh_hv16 = element("text");
		prop(__nsh_hv16, "style", {
			fontSize: 14,
			color: "#D2D3DC",
			numberOfLines: 1,
			textOverflow: "ellipsis"
		});
		insert(__nsh_hv16, () => gJoin([
			listing().title ? read().channel : "",
			read().source,
			listing().timeSpan
		]) || " ");
		const __nsh_hv17 = element("text");
		prop(__nsh_hv17, "accessible", true);
		prop(__nsh_hv17, "role", "header");
		prop(__nsh_hv17, "style", {
			color: gText,
			fontSize: size,
			height: size + 8,
			fontWeight: "700",
			numberOfLines: 1,
			textOverflow: "ellipsis"
		});
		insert(__nsh_hv17, () => listing().title || read().channel || read().groups.label);
		const __nsh_hv18 = element("text");
		prop(__nsh_hv18, "style", {
			color: "#C4C4CF",
			fontSize: short ? 14 : 16,
			lineHeight: 21,
			height: short ? 21 : 42,
			numberOfLines: short ? 1 : 2,
			textOverflow: "ellipsis"
		});
		insert(__nsh_hv18, () => listing().title && read().description || " ");
		const __nsh_hv19 = element("text");
		prop(__nsh_hv19, "style", {
			fontSize: 13,
			color: gMuted,
			numberOfLines: 1,
			textOverflow: "ellipsis"
		});
		insert(__nsh_hv19, () => read().next.title ? "Next  ·  " + gJoin([read().next.title, read().next.timeSpan]) : " ");
		append(__nsh_hv15, __nsh_hv16);
		append(__nsh_hv15, __nsh_hv17);
		append(__nsh_hv15, __nsh_hv18);
		append(__nsh_hv15, __nsh_hv19);
		return __nsh_hv15;
	})();
}
function clockMinutes(label) {
	const match = /^(\d{1,2}):(\d{2})\s*(am|pm)?$/i.exec(label.slice(label.lastIndexOf("·") + 1).trim());
	if (!match) return;
	const hour = Number(match[1]), minute = Number(match[2]);
	const period = match[3]?.toLowerCase();
	if (minute > 59 || (period ? hour < 1 || hour > 12 : hour > 23)) return;
	return minute + 60 * (period ? hour % 12 + (period === "pm" ? 12 : 0) : hour);
}
function airScale(time, wide) {
	const minutes = clockMinutes(time);
	const lead = (minutes ?? 0) % 30;
	const span = wide ? 90 : 60;
	const at = (value) => `${100 * value / span}%`;
	const label = (offset) => {
		if (minutes === void 0) return offset ? "" : time;
		const value = (minutes - lead + offset) % 1440;
		return String(Math.floor(value / 60)).padStart(2, "0") + ":" + String(value % 60).padStart(2, "0");
	};
	const clip = (part, floor = 0) => {
		const a = part?.startOffsetMinutes, b = part?.endOffsetMinutes;
		if (!part?.title.trim() || a === void 0 || b === void 0 || !Number.isFinite(a) || !Number.isFinite(b)) return;
		const start = Math.max(floor, a + lead), end = Math.min(span, b + lead);
		return end > start ? {
			start,
			end,
			title: part.title,
			time: part.timeSpan
		} : void 0;
	};
	return {
		lead,
		at,
		label,
		clip,
		halves: Array.from({ length: span / 30 }, (_, i) => i * 30)
	};
}
const middle = (f) => Math.floor(f.rows.length / 2);
const nearby = (rows) => {
	const at = Math.max(0, rows.findIndex((row) => row.focused));
	const first = Math.max(0, Math.min(at - 4, rows.length - 9));
	return rows.slice(first, first + 9);
};
function mWatched(value) {
	return value === 100 ? "Watched" : value ? `${value}% watched` : "";
}
function rAfterLayout(focused) {
	let node = null;
	return {
		ref: focused ? (current) => {
			node = current;
		} : void 0,
		onLayout: focused ? () => {
			node?.reveal({
				vertical: "nearest",
				animated: false
			});
			node = null;
		} : void 0
	};
}
function rInitials(source) {
	const words = source.replace(/[^A-Za-z0-9\s]/g, " ").trim().split(/\s+/).filter(Boolean);
	if (words.length >= 2) return (words[0][0] + words[1][0]).toUpperCase();
	if (words.length === 1) return words[0].slice(0, 3).toUpperCase();
	return "TV";
}
const rJewels = [
	"#1B7F6E",
	"#2B63D9",
	"#D96B27",
	"#26A65B",
	"#8A4FD3",
	"#C83E4D"
];
function rJewelColor(seed) {
	let hash = 0;
	for (let i = 0; i < seed.length; i += 1) hash = hash * 31 + seed.charCodeAt(i) >>> 0;
	return rJewels[hash % rJewels.length];
}
function rStatusTone(kind, playing, busy, onLight) {
	if (playing) return onLight ? {
		bg: "#E6F4F1",
		ink: "#0F5E50",
		dot: "#16A34A"
	} : {
		bg: "#132E27",
		ink: "#5EEAD4",
		dot: "#34D399"
	};
	if (busy) return onLight ? {
		bg: "#FEF3C7",
		ink: "#92400E",
		dot: "#D97706"
	} : {
		bg: "#2E220D",
		ink: "#FCD34D",
		dot: "#FBBF24"
	};
	const k = kind.toLowerCase();
	if (k.includes("record") || k.includes("active") || k.includes("live")) return onLight ? {
		bg: "#FEE2E2",
		ink: "#991B1B",
		dot: "#DC2626"
	} : {
		bg: "#331419",
		ink: "#FDA4AF",
		dot: "#FF453A"
	};
	if (k.includes("fail") || k.includes("error")) return onLight ? {
		bg: "#FEE2E2",
		ink: "#991B1B",
		dot: "#DC2626"
	} : {
		bg: "#331419",
		ink: "#FCA5A5",
		dot: "#FF453A"
	};
	if (k.includes("complete") || k.includes("ready") || k.includes("done")) return onLight ? {
		bg: "#DCFCE7",
		ink: "#166534",
		dot: "#16A34A"
	} : {
		bg: "#122B22",
		ink: "#86EFAC",
		dot: "#34D399"
	};
	return onLight ? {
		bg: "#E4E4E7",
		ink: "#27272A",
		dot: ""
	} : {
		bg: "#27272A",
		ink: "#D4D4D8",
		dot: ""
	};
}
const mInk = "#000000";
const mText = "#FFFFFF";
const mSoft = "#E6E2E2";
const mDim = "#A8A4A6";
const mGlass = "#2A272ABF";
const mPicked = "#5A5659E6";
const mCaption = "#1D1C20";
const mBlank = "#3A3336";
const mLine = "#FFFFFF1F";
const mRed = "#FF9C93";
const mRow = {
	flexDirection: "row",
	flexWrap: "wrap",
	alignItems: "center",
	gap: 6
};
function mReveal(focused) {
	let node = null;
	return {
		ref: focused ? (current) => {
			node = current;
		} : void 0,
		onLayout: focused ? () => {
			node?.reveal({
				horizontal: "nearest",
				vertical: "nearest",
				animated: false
			});
			node = null;
		} : void 0
	};
}
/** Decorative only: hidden from accessibility and never a press target. */
function mPhoto(index, shades) {
	const tint = tones[index % tones.length] ?? tones[0];
	return (() => {
		const __nsh_hv20 = element("view");
		prop(__nsh_hv20, "accessible", false);
		prop(__nsh_hv20, "style", {
			...mFill,
			overflow: "hidden",
			pointerEvents: "none"
		});
		const __nsh_hv21 = element("view");
		prop(__nsh_hv21, "accessible", false);
		prop(__nsh_hv21, "style", {
			...mFill,
			backgroundImage: `linear-gradient(to right, ${mInk} 0%, ${tint} 100%)`
		});
		append(__nsh_hv20, __nsh_hv21);
		insert(__nsh_hv20, () => shades.map((shade) => (() => {
			const __nsh_hv22 = element("view");
			prop(__nsh_hv22, "accessible", false);
			prop(__nsh_hv22, "style", {
				...mFill,
				backgroundImage: shade
			});
			return __nsh_hv22;
		})()));
		return __nsh_hv20;
	})();
}
function mBackdrop() {
	return mPhoto(0, [`linear-gradient(to right, ${mInk}CC 0%, ${mInk}8C 36%, ${mInk}1A 70%, ${mInk}00 100%)`, `linear-gradient(to bottom, ${mInk}73 0%, ${mInk}00 20%, ${mInk}33 42%, ${mInk}D9 68%, ${mInk} 88%)`]);
}
function mCardArt(index, value) {
	return (() => {
		const __nsh_hv23 = element("view");
		prop(__nsh_hv23, "style", {
			width: "100%",
			aspectRatio: 2.1,
			overflow: "hidden",
			backgroundColor: mBlank
		});
		insert(__nsh_hv23, [() => mPhoto(1 + index % 6, [`linear-gradient(to bottom, ${mInk}00 60%, ${mInk}59 100%)`]), () => value ? (() => {
			const __nsh_hv24 = element("view");
			prop(__nsh_hv24, "style", {
				position: "absolute",
				right: 0,
				bottom: 0,
				left: 0,
				height: 4,
				backgroundColor: "#FFFFFF59"
			});
			const __nsh_hv25 = element("view");
			prop(__nsh_hv25, "style", {
				height: 4,
				width: `${value}%`,
				backgroundColor: mText
			});
			append(__nsh_hv24, __nsh_hv25);
			return __nsh_hv24;
		})() : null]);
		return __nsh_hv23;
	})();
}
function mCardText(title, value, focused, compact = false) {
	return (() => {
		const __nsh_hv26 = element("view");
		prop(__nsh_hv26, "style", {
			paddingHorizontal: compact ? 6 : 14,
			paddingVertical: compact ? 7 : 10,
			gap: 2,
			minHeight: 62
		});
		const __nsh_hv27 = element("text");
		prop(__nsh_hv27, "style", {
			color: focused ? mInk : mText,
			fontSize: compact ? 15 : 17,
			fontWeight: "600",
			numberOfLines: 2,
			textOverflow: "ellipsis"
		});
		insert(__nsh_hv27, title);
		append(__nsh_hv26, __nsh_hv27);
		insert(__nsh_hv26, () => value ? (() => {
			const __nsh_hv28 = element("text");
			prop(__nsh_hv28, "style", {
				color: focused ? "#4A4648" : mDim,
				fontSize: compact ? 12 : 14,
				fontWeight: "500",
				numberOfLines: 1,
				textOverflow: "ellipsis"
			});
			insert(__nsh_hv28, () => mWatched(value));
			return __nsh_hv28;
		})() : null);
		return __nsh_hv26;
	})();
}
function mPill({ id, label, name, run, focused, selected, destructive, large, wide }) {
	if (!run && !label) return null;
	const reveal = mReveal(focused);
	return (() => {
		const __nsh_hv29 = element("view");
		prop(__nsh_hv29, "testID", id);
		prop(__nsh_hv29, "accessible", true);
		prop(__nsh_hv29, "role", "button");
		prop(__nsh_hv29, "accessibilityLabel", name ?? label);
		prop(__nsh_hv29, "accessibilityState", {
			disabled: !run,
			selected: !!selected
		});
		prop(__nsh_hv29, "onPress", run);
		prop(__nsh_hv29, "hoverStyle", run ? { opacity: .84 } : void 0);
		((__nsh_ho, __nsh_hk) => ref(__nsh_ho[__nsh_hk], __nsh_hv29) || (__nsh_ho[__nsh_hk] = __nsh_hv29))(reveal, "ref");
		bindProp(__nsh_hv29, "onLayout", () => reveal.onLayout);
		prop(__nsh_hv29, "style", {
			width: wide ? "100%" : void 0,
			minHeight: large ? 54 : 44,
			minWidth: large ? 54 : 44,
			maxWidth: "100%",
			flexShrink: 0,
			paddingHorizontal: large ? 24 : 16,
			borderWidth: 1,
			borderRadius: 27,
			borderColor: focused ? mText : mLine,
			backgroundColor: focused ? mText : selected ? mPicked : mGlass,
			alignItems: "center",
			justifyContent: "center"
		});
		const __nsh_hv30 = element("text");
		prop(__nsh_hv30, "style", {
			color: focused ? destructive ? "#9E1B12" : mInk : !run ? mDim : destructive ? mRed : mText,
			fontSize: large ? 19 : 16,
			fontWeight: focused || selected || large ? "600" : "500",
			numberOfLines: 1,
			textOverflow: "ellipsis"
		});
		insert(__nsh_hv30, destructive ? "! " + label : label);
		append(__nsh_hv29, __nsh_hv30);
		return __nsh_hv29;
	})();
}
function mAction(id, control, fallback, large, wide) {
	if (!control) return null;
	return mPill({
		id,
		label: control.label || (control.run ? fallback || "Action" : ""),
		run: control.run,
		focused: control.focused,
		selected: control.selected,
		destructive: control.destructive,
		large,
		wide
	});
}
function mStep(id, label, run) {
	return run ? mPill({
		id,
		label,
		run
	}) : null;
}
function mPager(id, previous, next) {
	return previous || next ? (() => {
		const __nsh_hv31 = element("view");
		prop(__nsh_hv31, "style", mRow);
		insert(__nsh_hv31, [() => mStep(id + "-previous", "‹ Previous", previous), () => mStep(id + "-next", "Next ›", next)]);
		return __nsh_hv31;
	})() : null;
}
function mTitle(text, size, lines = 1) {
	return (() => {
		const __nsh_hv32 = element("text");
		prop(__nsh_hv32, "accessible", true);
		prop(__nsh_hv32, "role", "header");
		prop(__nsh_hv32, "style", {
			color: mText,
			fontSize: size,
			fontWeight: size > 40 ? "800" : "600",
			numberOfLines: lines,
			textOverflow: "ellipsis"
		});
		insert(__nsh_hv32, text);
		return __nsh_hv32;
	})();
}
function mShelf(text) {
	return (() => {
		const __nsh_hv33 = element("text");
		prop(__nsh_hv33, "accessible", true);
		prop(__nsh_hv33, "role", "header");
		prop(__nsh_hv33, "style", {
			color: mDim,
			fontSize: 21,
			fontWeight: "600",
			numberOfLines: 1
		});
		insert(__nsh_hv33, text);
		return __nsh_hv33;
	})();
}
function mNote(text) {
	return text ? (() => {
		const __nsh_hv34 = element("text");
		prop(__nsh_hv34, "style", {
			color: mSoft,
			fontSize: 17,
			fontWeight: "500"
		});
		insert(__nsh_hv34, text);
		return __nsh_hv34;
	})() : null;
}
function mBody(text) {
	return text ? (() => {
		const __nsh_hv35 = element("text");
		prop(__nsh_hv35, "style", {
			color: mText,
			fontSize: 17
		});
		insert(__nsh_hv35, text);
		return __nsh_hv35;
	})() : null;
}
function mTop(id, label, close) {
	return [() => backChevron(id + "-close", close.run), (() => {
		const __nsh_hv36 = element("view");
		prop(__nsh_hv36, "style", { marginHorizontal: 8 });
		insert(__nsh_hv36, () => mTitle(label, 24));
		return __nsh_hv36;
	})()];
}
function mPercent(completed, position, duration) {
	if (completed) return 100;
	if (typeof position !== "number" || typeof duration !== "number" || !Number.isFinite(position) || !Number.isFinite(duration) || position <= 0 || duration <= 0) return 0;
	return Math.max(1, Math.min(99, Math.floor(position / duration * 100)));
}
function mProgress(value) {
	return value ? (() => {
		const __nsh_hv37 = element("view");
		prop(__nsh_hv37, "style", { gap: 5 });
		const __nsh_hv38 = element("text");
		prop(__nsh_hv38, "style", {
			color: mSoft,
			fontSize: 13,
			fontWeight: "600",
			numberOfLines: 1
		});
		insert(__nsh_hv38, () => mWatched(value));
		const __nsh_hv39 = element("view");
		prop(__nsh_hv39, "style", {
			height: 3,
			borderRadius: 2,
			overflow: "hidden",
			backgroundColor: "#FFFFFF4D"
		});
		const __nsh_hv40 = element("view");
		prop(__nsh_hv40, "style", {
			height: 3,
			width: `${value}%`,
			backgroundColor: mText
		});
		append(__nsh_hv39, __nsh_hv40);
		append(__nsh_hv37, __nsh_hv38);
		append(__nsh_hv37, __nsh_hv39);
		return __nsh_hv37;
	})() : null;
}
function mCard(id, card, index, art, compact) {
	const value = mPercent(card.completed, card.positionSecs, card.durationSecs);
	const reveal = mReveal(card.focused);
	return (() => {
		const __nsh_hv41 = element("view");
		prop(__nsh_hv41, "testID", id + "-" + index);
		prop(__nsh_hv41, "accessible", true);
		bindProp(__nsh_hv41, "role", () => card.select ? "button" : void 0);
		bindProp(__nsh_hv41, "accessibilityLabel", () => [card.title, mWatched(value)].filter(Boolean).join(", "));
		bindProp(__nsh_hv41, "onPress", () => card.select);
		bindProp(__nsh_hv41, "hoverStyle", () => card.select ? { opacity: .84 } : void 0);
		((__nsh_ho, __nsh_hk) => ref(__nsh_ho[__nsh_hk], __nsh_hv41) || (__nsh_ho[__nsh_hk] = __nsh_hv41))(reveal, "ref");
		bindProp(__nsh_hv41, "onLayout", () => reveal.onLayout);
		bindProp(__nsh_hv41, "style", () => ({
			flex: 1,
			minWidth: 0,
			borderWidth: 3,
			borderRadius: 18,
			borderColor: card.focused ? mText : "#00000000",
			backgroundColor: card.focused ? mText : mCaption,
			overflow: "hidden"
		}));
		insert(__nsh_hv41, [() => mCardArt(art, value), () => mCardText(card.title, value, card.focused, compact)]);
		return __nsh_hv41;
	})();
}
function mBrowse(f) {
	const id = "uhf-" + f.kind;
	const columns = f.columns > 0 && Number.isFinite(f.columns) ? Math.max(1, Math.floor(f.columns)) : 1;
	const { width, height } = windowSize();
	const compact = width < 680 || height < 540;
	const gutter = compact ? 12 : 32;
	const gap = compact ? 8 : 20;
	const smallCards = (width - 2 * gutter - (columns - 1) * gap) / columns < 175;
	const pinPager = width >= 1e3 && height >= 540;
	const pager = mPager(id, f.previousPage, f.nextPage);
	const count = [f.cards.length ? `${f.offset + 1}–${f.offset + f.cards.length}` : "", f.hasMore ? "More available" : ""].filter(Boolean).join(" · ");
	const empty = f.empty || !f.cards.length;
	return (() => {
		const __nsh_hv42 = element("view");
		prop(__nsh_hv42, "testID", id);
		bindProp(__nsh_hv42, "style", () => ({
			width: windowSize().width,
			height: windowSize().height,
			minHeight: 0,
			backgroundColor: mInk
		}));
		const __nsh_hv43 = element("view");
		prop(__nsh_hv43, "style", {
			...mRow,
			justifyContent: "space-between",
			paddingLeft: backLeft,
			paddingRight: compact ? 12 : 24,
			paddingTop: backTop,
			paddingBottom: 8
		});
		const __nsh_hv44 = element("view");
		prop(__nsh_hv44, "style", mRow);
		insert(__nsh_hv44, () => mTop(id, f.kind === "movies" ? "Movies" : "Shows", f.close));
		append(__nsh_hv43, __nsh_hv44);
		insert(__nsh_hv43, [() => f.tabs.length || f.tools.length ? (() => {
			const __nsh_hv45 = element("view");
			prop(__nsh_hv45, "style", {
				...mRow,
				maxWidth: "100%"
			});
			insert(__nsh_hv45, [() => f.tabs.map((tab, index) => mAction(id + "-tab-" + index, tab)), () => f.tools.map((tool, index) => mAction(id + "-tool-" + index, tool))]);
			return __nsh_hv45;
		})() : null, pinPager ? pager : null]);
		const __nsh_hv46 = element("scroll");
		prop(__nsh_hv46, "style", {
			flex: 1,
			minHeight: 0
		});
		prop(__nsh_hv46, "contentStyle", {
			paddingHorizontal: gutter,
			paddingTop: compact ? 10 : 20,
			paddingBottom: 32,
			gap: compact ? 10 : 14
		});
		const __nsh_hv48 = element("view");
		prop(__nsh_hv48, "style", mRow);
		insert(__nsh_hv48, [
			() => mAction(id + "-source", f.source, "Source"),
			() => mStep(id + "-category-previous", "‹ Category", f.previousCategory),
			() => mAction(id + "-category", f.category, "Categories"),
			() => mStep(id + "-category-next", "Category ›", f.nextCategory)
		]);
		const __nsh_hv53 = element("view");
		prop(__nsh_hv53, "style", mRow);
		insert(__nsh_hv53, [
			() => mAction(id + "-empty-action", f.emptyAction),
			() => f.retry?.run ? mAction(id + "-retry", f.retry, "Retry") : null,
			() => f.loadMore?.run ? mAction(id + "-load-more", f.loadMore, "Load more") : null
		]);
		append(__nsh_hv46, __nsh_hv48);
		append(__nsh_hv46, __nsh_hv53);
		insert(__nsh_hv46, [() => f.searchVisible ? mNote("Search is open") : null, () => f.heroTitle || f.heroMetadata || f.status ? (() => {
			const __nsh_hv47 = element("view");
			prop(__nsh_hv47, "style", {
				width: "100%",
				maxWidth: 680,
				paddingTop: compact ? 18 : 110,
				paddingBottom: 14,
				gap: 10
			});
			insert(__nsh_hv47, [
				() => f.heroTitle ? mTitle(f.heroTitle, compact ? 34 : 60, 2) : null,
				() => mNote(f.heroMetadata),
				() => mBody(f.status)
			]);
			return __nsh_hv47;
		})() : null], __nsh_hv48);
		insert(__nsh_hv46, [
			() => count || !pinPager && pager ? (() => {
				const __nsh_hv49 = element("view");
				prop(__nsh_hv49, "style", {
					...mRow,
					justifyContent: "space-between",
					paddingTop: 8
				});
				insert(__nsh_hv49, [() => count ? mShelf(count) : (() => {
					return element("view");
				})(), pinPager ? null : pager]);
				return __nsh_hv49;
			})() : null,
			() => Array.from({ length: Math.ceil(f.cards.length / columns) }, (_, row) => (() => {
				const __nsh_hv51 = element("view");
				prop(__nsh_hv51, "style", {
					flexDirection: "row",
					alignItems: "flex-start",
					gap
				});
				insert(__nsh_hv51, () => Array.from({ length: columns }, (_, column) => {
					const index = row * columns + column;
					const card = f.cards[index];
					return card ? mCard(id, card, index, f.offset + index, smallCards) : (() => {
						const __nsh_hv52 = element("view");
						prop(__nsh_hv52, "style", {
							flex: 1,
							minWidth: 0
						});
						return __nsh_hv52;
					})();
				}));
				return __nsh_hv51;
			})()),
			() => empty ? mBody(f.emptyText || (f.loading ? "Loading titles…" : "No titles in this view")) : null
		], __nsh_hv53);
		append(__nsh_hv42, __nsh_hv43);
		append(__nsh_hv42, __nsh_hv46);
		insert(__nsh_hv42, () => mBackdrop(), __nsh_hv43);
		return __nsh_hv42;
	})();
}
function mEpisode(id, episode, index, width) {
	const reveal = mReveal(episode.focused);
	const value = mPercent(episode.completed, episode.positionSecs, episode.durationSecs);
	return (() => {
		const __nsh_hv54 = element("view");
		((__nsh_ho, __nsh_hk) => ref(__nsh_ho[__nsh_hk], __nsh_hv54) || (__nsh_ho[__nsh_hk] = __nsh_hv54))(reveal, "ref");
		bindProp(__nsh_hv54, "onLayout", () => reveal.onLayout);
		bindProp(__nsh_hv54, "style", () => ({
			width,
			flexShrink: 0,
			borderWidth: 3,
			borderRadius: 18,
			borderColor: episode.focused ? mText : episode.selected ? "#FFFFFF80" : "#00000000",
			backgroundColor: episode.focused ? mText : mCaption,
			overflow: "hidden"
		}));
		const __nsh_hv55 = element("view");
		prop(__nsh_hv55, "testID", id);
		prop(__nsh_hv55, "accessible", true);
		bindProp(__nsh_hv55, "role", () => episode.select || episode.run ? "button" : void 0);
		bindProp(__nsh_hv55, "accessibilityLabel", () => episode.label);
		bindProp(__nsh_hv55, "accessibilityState", () => ({ selected: episode.selected }));
		bindProp(__nsh_hv55, "onPress", () => episode.select ?? episode.run);
		bindProp(__nsh_hv55, "hoverStyle", () => episode.select ?? episode.run ? { opacity: .84 } : void 0);
		insert(__nsh_hv55, [() => mCardArt(index, value), () => mCardText(episode.label, value, episode.focused)]);
		append(__nsh_hv54, __nsh_hv55);
		insert(__nsh_hv54, () => episode.select && episode.run ? (() => {
			const __nsh_hv56 = element("view");
			prop(__nsh_hv56, "style", {
				paddingHorizontal: 12,
				paddingBottom: 12,
				alignItems: "flex-start"
			});
			insert(__nsh_hv56, () => mPill({
				id: id + "-play",
				label: "Play",
				name: "Play " + episode.label,
				run: episode.run
			}));
			return __nsh_hv56;
		})() : null);
		return __nsh_hv54;
	})();
}
function mDetail(f) {
	const id = "uhf-" + f.kind;
	const { width, height } = windowSize();
	const compact = width < 680 || height < 540;
	const gutter = compact ? 12 : 32;
	const episodeWidth = Math.max(1, Math.min(272, width - gutter * 2));
	const strip = {
		flexDirection: "row",
		alignItems: "flex-start",
		gap: compact ? 10 : 20,
		paddingVertical: 3
	};
	return (() => {
		const __nsh_hv57 = element("view");
		prop(__nsh_hv57, "testID", id + "-detail");
		prop(__nsh_hv57, "style", {
			flex: 1,
			minHeight: 0,
			backgroundColor: mInk
		});
		const __nsh_hv58 = element("view");
		prop(__nsh_hv58, "style", {
			...mRow,
			paddingLeft: backLeft,
			paddingRight: gutter,
			paddingTop: backTop,
			paddingBottom: 8
		});
		insert(__nsh_hv58, () => mTop(id, f.kind === "movies" ? "Movies" : "Shows", f.close));
		const __nsh_hv59 = element("scroll");
		prop(__nsh_hv59, "style", {
			flex: 1,
			minHeight: 0
		});
		prop(__nsh_hv59, "contentStyle", {
			paddingHorizontal: gutter,
			paddingTop: compact ? 8 : 20,
			paddingBottom: 32,
			gap: compact ? 12 : 20
		});
		const __nsh_hv60 = element("view");
		bindProp(__nsh_hv60, "style", () => ({
			width: "100%",
			maxWidth: 560,
			paddingTop: compact ? 16 : f.kind === "movies" ? 150 : 60,
			gap: 12
		}));
		insert(__nsh_hv60, [
			() => mTitle(f.title, compact ? 36 : 64, 3),
			() => mNote(f.metadata),
			() => compact ? null : mBody(f.plot),
			() => mBody(f.status),
			() => mProgress(mPercent(f.completed, f.positionSecs, f.durationSecs))
		]);
		append(__nsh_hv59, __nsh_hv60);
		insert(__nsh_hv59, [
			() => f.actions.length ? (() => {
				const __nsh_hv61 = element("view");
				prop(__nsh_hv61, "style", {
					...mRow,
					gap: 12,
					width: "100%",
					maxWidth: 520
				});
				insert(__nsh_hv61, () => f.actions.map((control, index) => mAction(id + "-action-" + index, control, void 0, true, index === 0)));
				return __nsh_hv61;
			})() : null,
			() => compact ? mBody(f.plot) : null,
			() => f.seasons.length || f.previousSeason || f.nextSeason ? (() => {
				const __nsh_hv62 = element("view");
				prop(__nsh_hv62, "style", {
					gap: 12,
					borderTopWidth: 1,
					borderColor: mLine,
					paddingTop: 18
				});
				const __nsh_hv63 = element("scroll");
				prop(__nsh_hv63, "horizontal", true);
				prop(__nsh_hv63, "contentStyle", strip);
				insert(__nsh_hv63, () => f.seasons.map((season, index) => mAction(id + "-season-" + index, season)));
				append(__nsh_hv62, __nsh_hv63);
				insert(__nsh_hv62, [() => mShelf("Seasons"), () => mPager(id + "-season", f.previousSeason, f.nextSeason)], __nsh_hv63);
				return __nsh_hv62;
			})() : null,
			() => f.episodes.length || f.previousPage || f.nextPage ? (() => {
				const __nsh_hv64 = element("view");
				prop(__nsh_hv64, "style", { gap: 8 });
				insert(__nsh_hv64, [
					() => f.kind === "shows" ? mShelf("Episodes") : null,
					() => mPager(id, f.previousPage, f.nextPage),
					() => f.episodes.length ? (() => {
						const __nsh_hv65 = element("scroll");
						prop(__nsh_hv65, "horizontal", true);
						prop(__nsh_hv65, "contentStyle", strip);
						insert(__nsh_hv65, () => f.episodes.map((episode, index) => mEpisode(id + "-episode-" + index, episode, index, episodeWidth)));
						return __nsh_hv65;
					})() : null
				]);
				return __nsh_hv64;
			})() : null
		]);
		append(__nsh_hv57, __nsh_hv58);
		append(__nsh_hv57, __nsh_hv59);
		insert(__nsh_hv57, () => mBackdrop(), __nsh_hv58);
		return __nsh_hv57;
	})();
}
function renderMedia(f) {
	return f.page === "detail" ? mDetail(f) : mBrowse(f);
}
const byTouch = () => platform.idiom === "phone" || platform.idiom === "pad";
function createGlide(read, axis, pitch, halfHour) {
	const along = signal(0);
	const drift = signal(0);
	const gliding = signal(false);
	let view = 0;
	let placed = false;
	let dragging;
	let from = {
		x: 0,
		y: 0
	};
	let sent;
	let seen = untracked(read);
	let coast = 0;
	let movedAt = 0;
	const turn = () => (halfHour?.() ?? 0) * .6;
	const name = (row) => row?.rowKey ?? row?.channel;
	const focusAt = (f) => f.rows.findIndex((row) => row.focused);
	const open = (f) => !f.covered && !f.columnsOpen && f.rows.length > 0 && !f.emptyMessage;
	function bound(f, want) {
		const most = Math.max(0, f.rows.length * pitch() - view);
		const at = focusAt(f);
		const low = at < middle(f) || !f.rowUp ? 0 : -view;
		const high = f.rows.length - 1 - at < middle(f) || !f.rowDown ? most : most + view;
		return Math.max(low, Math.min(high, want));
	}
	function reveal(f) {
		const at = focusAt(f);
		if (at < 0 || !view) return;
		const top = at * pitch();
		along.set(Math.max(0, Math.min(top, Math.max(along(), top + pitch() - view))));
	}
	function shifted(before, after) {
		for (let i = 0; i < before.rows.length; i++) {
			const j = after.rows.findIndex((row) => name(row) === name(before.rows[i]));
			if (j >= 0) return j - i;
		}
	}
	function steer(f) {
		if (!open(f) || sent === f) return;
		if (turn() && Math.abs(drift()) >= turn()) {
			const run = drift() < 0 ? f.later : f.earlier;
			if (!run) return drift.set(0);
			sent = f;
			return run();
		}
		if (dragging !== "rows" && !gliding()) return;
		const at = focusAt(f);
		const centre = along() + Math.min(view, f.rows.length * pitch()) / 2;
		const steps = Math.max(0, Math.min(f.rows.length - 1, Math.floor(centre / pitch()))) - at;
		const run = steps > 0 ? f.rowDown : f.rowUp;
		if (at < 0 || !steps || !run) return;
		sent = f;
		if (f.wheelRows) f.wheelRows(steps);
		else run();
	}
	function stop() {
		if (coast) cancelAnimationFrame(coast);
		coast = 0;
		if (gliding()) gliding.set(false);
	}
	function release(speed = 0) {
		const rows = dragging === "rows";
		dragging = void 0;
		if (Math.abs(drift()) < turn() || !turn()) drift.set(0);
		if (!rows || Math.abs(speed) < 80) return;
		let last = 0;
		gliding.set(true);
		const step = (now) => {
			const elapsed = last ? Math.min(.05, (now - last) / 1e3) : 1 / 60;
			last = now;
			const f = read();
			const want = bound(f, along() - speed * elapsed);
			speed *= Math.exp(-3 * elapsed);
			if (!open(f) || want === along() || Math.abs(speed) < 40) return stop();
			along.set(want);
			steer(f);
			coast = requestAnimationFrame(step);
		};
		coast = requestAnimationFrame(step);
	}
	effect(() => {
		const f = read();
		untracked(() => {
			const before = seen;
			if (f === before) return;
			seen = f;
			const moved = shifted(before, f);
			if (!open(f)) {
				stop();
				dragging = void 0;
				drift.set(0);
				return;
			}
			if (moved === void 0) {
				stop();
				along.set(0);
				reveal(f);
			} else along.set(bound(f, along() + moved * pitch()));
			if (sent === before && drift() && f.time !== before.time) drift.set(drift() + (drift() < 0 ? 1 : -1) * (halfHour?.() ?? 0));
			if (sent !== before && !dragging && !gliding() && name(before.rows[focusAt(before)]) !== name(f.rows[focusAt(f)])) {
				along.set(Math.max(0, Math.min(along(), f.rows.length * pitch() - view)));
				reveal(f);
			}
			if (f.keys && !dragging) {
				stop();
				drift.set(0);
				reveal(f);
				return;
			}
			if (!dragging && Math.abs(drift()) < turn()) drift.set(0);
			steer(f);
		});
	});
	cleanup(stop);
	return {
		along,
		drift,
		gliding,
		stop,
		pan: PanResponder.create({
			onPanResponderGrant: () => {
				stop();
				sent = void 0;
				dragging = axis === "x" ? "rows" : "unset";
				from = {
					x: 0,
					y: 0
				};
			},
			onPanResponderMove: (e, g) => {
				const f = read();
				movedAt = e.nativeEvent.timestamp;
				if (!dragging || !open(f)) return;
				if (!g.dx && !g.dy) return;
				if (dragging === "unset") dragging = halfHour && Math.abs(g.dx) > Math.abs(g.dy) ? "time" : "rows";
				const x = g.dx - from.x, y = g.dy - from.y;
				from = {
					x: g.dx,
					y: g.dy
				};
				if (dragging === "time") drift.set(drift() + x);
				else along.set(bound(f, along() - (axis === "x" ? x : y)));
				steer(f);
			},
			onPanResponderRelease: (e, g) => release(e.nativeEvent.timestamp - movedAt > 80 ? 0 : axis === "x" ? g.vx : g.vy),
			onPanResponderTerminate: () => release()
		}).panHandlers,
		measure(size) {
			view = size;
			const f = untracked(read);
			untracked(() => {
				if (placed) along.set(bound(f, along()));
				else reveal(f);
			});
			placed = true;
		}
	};
}
function glideStopper(glide) {
	return () => glide.gliding() ? (() => {
		const __nsh_hv66 = element("view");
		prop(__nsh_hv66, "accessible", false);
		bindProp(__nsh_hv66, "onTouchStart", () => glide.stop);
		prop(__nsh_hv66, "onPress", () => {});
		prop(__nsh_hv66, "style", mFill);
		return __nsh_hv66;
	})() : null;
}
function shelfWheel(read) {
	let carry = 0;
	let last = 0;
	return (e) => {
		const { x, y } = e.delta;
		const f = read();
		if (e.modifiers.control || e.modifiers.platform || !(e.modifiers.shift || Math.abs(x) > Math.abs(y))) return;
		const distance = Math.abs(x) >= Math.abs(y) ? x : y;
		if (!Number.isFinite(distance) || f.covered || f.columnsOpen) return;
		const now = Date.now();
		if (now - last > 220 || carry * distance < 0) carry = 0;
		last = now;
		const total = carry + distance / (e.deltaMode === "lines" ? 1 : 60);
		const steps = Math.max(-9, Math.min(9, Math.trunc(total)));
		carry = total - Math.trunc(total);
		const run = steps > 0 ? f.rowDown : f.rowUp;
		if (!steps || !run) return;
		if (f.wheelRows) f.wheelRows(steps);
		else run();
	};
}
function homeFacts(f) {
	const { width, height } = windowSize();
	const wide = width - f.columnsWidth >= 820;
	const current = f.rows.find((row) => row.focused);
	const nav = f.navigation ?? [];
	const cardWidth = wide ? Math.round(Math.min(270, Math.max(146, width * .14))) : 142;
	const short = height < 610;
	const heroHeight = short ? 148 : wide ? Math.max(240, height * .57) : Math.max(216, Math.min(540, height * .41));
	const listing = gListing(current);
	const title = current?.state === "unavailable" ? "Unavailable" : listing.title || current?.channel || f.groups.label;
	const openGuide = f.switchPage;
	const browsingMenu = !!(f.destinationFocus || f.listFocus || f.addPlaylist?.focused);
	const list = f.favorites?.run ? f.favorites : f.allChannels?.run ? f.allChannels : void 0;
	const listID = f.favorites?.run ? "uhf-home-favorites" : "uhf-home-all";
	const addRef = gReveal(!!f.addPlaylist?.focused);
	const listRef = gReveal(!!f.listFocus);
	const entries = 1 + nav.length + (list ? 1 : 0) + (f.addPlaylist ? 1 : 0);
	const head = height < 860 ? 6 : 16;
	const room = height - 36 - 24 - 30 - 2 * head;
	const gap = room / entries >= 49 ? 5 : 2;
	const row = Math.max(44, Math.min(width * .034, room / entries - gap));
	return {
		menu: {
			head,
			gap,
			row,
			text: Math.max(16, Math.min(18, row * .42))
		},
		f,
		width,
		height,
		wide,
		current,
		nav,
		cardWidth,
		short,
		heroHeight,
		listing,
		title,
		openGuide,
		browsingMenu,
		list,
		listID,
		addRef,
		listRef
	};
}
function mountedHome(read) {
	const first = untracked(read);
	const { wide, short, heroHeight, cardWidth } = untracked(() => homeFacts(first));
	let page = null;
	let shelf = null;
	const native = byTouch();
	const follow = (f) => !native || f.keys || f === first;
	const pitch = cardWidth + 6 + shelfGap;
	const shelfWidth = signal(0);
	const cardsShown = () => Math.max(1, Math.floor((shelfWidth() + shelfGap) / pitch));
	const endRoom = () => Math.max(0, shelfWidth() + shelfGap - cardsShown() * pitch);
	const leading = (f) => Math.max(0, f.rows.findIndex((row) => row.focused) + 1 - cardsShown());
	effect(() => {
		const f = read();
		const x = leading(f) * pitch;
		if (!follow(f)) return;
		page?.scrollTo({
			y: 0,
			animated: false
		});
		shelf?.scrollTo({
			x,
			animated: false
		});
	});
	const glide = native ? createGlide(read, "x", () => pitch) : void 0;
	const wheel = shelfWheel(read);
	const navWidth = () => Math.max(212, Math.min(256, windowSize().width * .18));
	const shelfHeight = cardWidth * .48 + 80;
	const shelfFrame = (cards) => glide ? (() => {
		const __nsh_hv67 = element("view");
		prop(__nsh_hv67, "testID", "uhf-shelf");
		spread(__nsh_hv67, glide.pan);
		spread(__nsh_hv67, panWatch);
		prop(__nsh_hv67, "panActivation", {
			activeOffsetX: 10,
			failOffsetY: 10
		});
		prop(__nsh_hv67, "onLayout", (e) => glide.measure(e.bounds.size.width));
		prop(__nsh_hv67, "style", {
			height: shelfHeight,
			overflow: "hidden"
		});
		const __nsh_hv68 = element("view");
		bindProp(__nsh_hv68, "style", () => ({
			flexDirection: "row",
			gap: shelfGap,
			left: -glide.along()
		}));
		insert(__nsh_hv68, cards);
		append(__nsh_hv67, __nsh_hv68);
		insert(__nsh_hv67, () => glideStopper(glide));
		return __nsh_hv67;
	})() : (() => {
		const __nsh_hv69 = element("view");
		prop(__nsh_hv69, "testID", "uhf-shelf");
		prop(__nsh_hv69, "onWheel", wheel);
		prop(__nsh_hv69, "onLayout", (e) => shelfWidth.set(e.bounds.size.width));
		const __nsh_hv70 = element("scroll");
		prop(__nsh_hv70, "horizontal", true);
		prop(__nsh_hv70, "scrollable", false);
		prop(__nsh_hv70, "ref", (node) => {
			shelf = node;
		});
		prop(__nsh_hv70, "style", { height: shelfHeight });
		bindProp(__nsh_hv70, "contentStyle", () => ({
			flexDirection: "row",
			gap: shelfGap,
			paddingRight: endRoom()
		}));
		insert(__nsh_hv70, cards);
		append(__nsh_hv69, __nsh_hv70);
		return __nsh_hv69;
	})();
	const part = (draw) => () => draw(homeFacts(read()));
	return (() => {
		const __nsh_hv71 = element("view");
		prop(__nsh_hv71, "testID", "uhf-guide");
		bindProp(__nsh_hv71, "style", () => ({
			flex: 1,
			minHeight: 0,
			marginLeft: first.columnsWidth
		}));
		const __nsh_hv72 = element("view");
		prop(__nsh_hv72, "style", {
			...mFill,
			pointerEvents: "none",
			backgroundColor: "#060508"
		});
		const __nsh_hv73 = element("view");
		prop(__nsh_hv73, "style", {
			flex: 1,
			minHeight: 0,
			flexDirection: "row"
		});
		const __nsh_hv86 = element("scroll");
		prop(__nsh_hv86, "ref", (node) => {
			page = node;
		});
		prop(__nsh_hv86, "style", {
			flex: 1,
			minWidth: 0,
			minHeight: 0
		});
		prop(__nsh_hv86, "contentStyle", {
			padding: wide ? 18 : 10,
			paddingLeft: wide ? 32 : 10
		});
		const __nsh_hv87 = element("view");
		prop(__nsh_hv87, "style", {
			flex: 1,
			minWidth: 0,
			gap: short ? 8 : 12
		});
		const __nsh_hv91 = element("view");
		prop(__nsh_hv91, "style", {
			minHeight: heroHeight,
			justifyContent: "flex-end",
			gap: short ? 4 : 12,
			paddingBottom: short ? 0 : 12,
			paddingLeft: 6
		});
		const __nsh_hv95 = element("view");
		prop(__nsh_hv95, "style", {
			flexDirection: "row",
			flexWrap: "wrap",
			gap: 7,
			paddingTop: 8
		});
		insert(__nsh_hv95, [
			() => part(({ f, width, height, wide, current, nav, cardWidth, short, heroHeight, listing, title, openGuide, browsingMenu, list, listID, addRef, listRef }) => [() => current?.select ? (() => {
				const __nsh_hv96 = element("view");
				prop(__nsh_hv96, "testID", "uhf-home-primary");
				prop(__nsh_hv96, "accessible", true);
				prop(__nsh_hv96, "role", "button");
				bindProp(__nsh_hv96, "accessibilityLabel", () => current.live ? "Watch live" : "Open program");
				bindProp(__nsh_hv96, "onPress", () => current.select);
				bindProp(__nsh_hv96, "onContextMenu", () => current.menu);
				bindProp(__nsh_hv96, "onLongPress", () => current.menu);
				prop(__nsh_hv96, "hoverStyle", { opacity: .82 });
				prop(__nsh_hv96, "style", {
					backgroundColor: browsingMenu ? "#FFFFFF26" : "#F03255",
					borderRadius: 32,
					height: wide ? 56 : 46,
					width: wide ? 220 : 154,
					justifyContent: "center",
					alignItems: "center"
				});
				const __nsh_hv97 = element("text");
				prop(__nsh_hv97, "style", {
					color: gText,
					fontSize: wide ? 20 : 16,
					fontWeight: "700"
				});
				insert(__nsh_hv97, () => current.live ? "▶   Watch live" : "More info");
				append(__nsh_hv96, __nsh_hv97);
				return __nsh_hv96;
			})() : null, () => gStep("uhf-guide-preview", "Open player", f.preview.open)]),
			() => routeButton(read, (f) => f.switchPage, (run, keys) => gPill("uhf-home-guide", "TV Guide", run, void 0, "TV Guide", 13, keys)),
			() => part(({ f, width, height, wide, current, nav, cardWidth, short, heroHeight, listing, title, openGuide, browsingMenu, list, listID, addRef, listRef }) => [() => gStep("uhf-home-menu", "•••", current?.menu, "Channel options")])
		]);
		append(__nsh_hv91, __nsh_hv95);
		insert(__nsh_hv91, () => part(({ f, width, height, wide, current, nav, cardWidth, short, heroHeight, listing, title, openGuide, browsingMenu, list, listID, addRef, listRef }) => [
			(() => {
				const __nsh_hv92 = element("view");
				prop(__nsh_hv92, "style", {
					alignSelf: "flex-start",
					borderRadius: 9,
					backgroundColor: "#150F0E99",
					paddingHorizontal: 10,
					paddingVertical: 5
				});
				insert(__nsh_hv92, () => gLine(f.favorite && f.favorites ? f.favorites.label : listing.live ? "Live" : "TV", 16, gText));
				return __nsh_hv92;
			})(),
			() => title ? (() => {
				const __nsh_hv93 = element("text");
				bindProp(__nsh_hv93, "style", () => ({
					color: gText,
					fontSize: short ? 26 : wide ? Math.min(74, width * .046) : 32,
					fontWeight: "900",
					numberOfLines: 2,
					textOverflow: "ellipsis"
				}));
				insert(__nsh_hv93, title);
				return __nsh_hv93;
			})() : null,
			() => gLine(gJoin([
				listing.title ? current?.channel || "" : "",
				listing.timeSpan,
				f.favorite && listing.live ? "Live" : ""
			]), 16, gText),
			() => !short && listing.title && f.description ? (() => {
				const __nsh_hv94 = element("text");
				prop(__nsh_hv94, "style", {
					maxWidth: 620,
					color: "#EEE9E9",
					fontSize: 16,
					numberOfLines: 3,
					textOverflow: "ellipsis"
				});
				insert(__nsh_hv94, () => f.description);
				return __nsh_hv94;
			})() : null
		]), __nsh_hv95);
		const __nsh_hv102 = element("view");
		prop(__nsh_hv102, "testID", "uhf-shelf-pages");
		prop(__nsh_hv102, "accessible", true);
		prop(__nsh_hv102, "role", "adjustable");
		prop(__nsh_hv102, "accessibilityLabel", "Channels");
		bindProp(__nsh_hv102, "accessibilityValue", () => ({ text: read().channel }));
		prop(__nsh_hv102, "accessibilityActions", [{
			name: "increment",
			label: "More channels"
		}, {
			name: "decrement",
			label: "Previous channels"
		}]);
		prop(__nsh_hv102, "onAccessibilityAction", (e) => (e.actionName === "increment" ? read().rowsDown : read().rowsUp)?.());
		prop(__nsh_hv102, "style", {
			height: 1,
			marginBottom: -1
		});
		append(__nsh_hv87, __nsh_hv91);
		append(__nsh_hv87, __nsh_hv102);
		insert(__nsh_hv87, () => part(({ f, width, height, wide, current, nav, cardWidth, short, heroHeight, listing, title, openGuide, browsingMenu, list, listID, addRef, listRef }) => [() => !wide ? (() => {
			const __nsh_hv88 = element("view");
			prop(__nsh_hv88, "style", {
				height: 48,
				flexDirection: "row",
				alignItems: "center",
				justifyContent: "space-between",
				paddingHorizontal: 8
			});
			const __nsh_hv89 = element("text");
			prop(__nsh_hv89, "accessible", true);
			prop(__nsh_hv89, "role", "header");
			prop(__nsh_hv89, "style", {
				fontSize: 26,
				fontWeight: "800",
				color: gText
			});
			const __nsh_hv90 = text("Home");
			append(__nsh_hv89, __nsh_hv90);
			append(__nsh_hv88, __nsh_hv89);
			insert(__nsh_hv88, () => gLine(f.time, 15, gText));
			return __nsh_hv88;
		})() : null]), __nsh_hv91);
		insert(__nsh_hv87, () => part(({ f, width, height, wide, current, nav, cardWidth, short, heroHeight, listing, title, openGuide, browsingMenu, list, listID, addRef, listRef }) => [(() => {
			const __nsh_hv98 = element("view");
			prop(__nsh_hv98, "style", {
				alignSelf: "center",
				flexDirection: "row",
				backgroundColor: "#00000080",
				borderRadius: 12,
				gap: 8,
				padding: 7
			});
			insert(__nsh_hv98, () => nearby(f.rows).map((row) => (() => {
				const __nsh_hv99 = element("view");
				prop(__nsh_hv99, "testID", "uhf-home-dot");
				bindProp(__nsh_hv99, "style", () => ({
					width: 7,
					height: 7,
					borderRadius: 4,
					backgroundColor: row.focused ? gText : "#FFFFFF60"
				}));
				return __nsh_hv99;
			})()));
			return __nsh_hv98;
		})(), (() => {
			const __nsh_hv100 = element("view");
			prop(__nsh_hv100, "style", {
				flexDirection: "row",
				alignItems: "center",
				justifyContent: "space-between",
				paddingRight: wide ? 30 : 0,
				gap: 6
			});
			const __nsh_hv101 = element("view");
			prop(__nsh_hv101, "accessible", true);
			prop(__nsh_hv101, "role", "button");
			bindProp(__nsh_hv101, "accessibilityLabel", () => f.groups.label || "Channels");
			bindProp(__nsh_hv101, "onPress", () => f.groups.run);
			prop(__nsh_hv101, "hoverStyle", { opacity: .76 });
			prop(__nsh_hv101, "style", {
				flex: 1,
				minWidth: 0,
				minHeight: 44,
				justifyContent: "center"
			});
			insert(__nsh_hv101, () => gLine(f.groups.label || "Channels", wide ? 22 : 17, "#D6D1D1"));
			append(__nsh_hv100, __nsh_hv101);
			insert(__nsh_hv100, () => gStep("uhf-guide-groups", "View all", f.groups.run, "Channel groups"));
			return __nsh_hv100;
		})()]), __nsh_hv102);
		insert(__nsh_hv87, [() => shelfFrame([() => part(({ f, browsingMenu }) => f.rows.map((row, n) => {
			const item = gListing(row);
			const focused = row.focused && !browsingMenu;
			let card = null;
			const settle = () => {
				if (!follow(f)) return;
				if (native ? focused : n === untracked(() => leading(f))) card?.reveal({
					horizontal: native ? "nearest" : "start",
					vertical: "nearest",
					animated: false
				});
			};
			return (() => {
				const __nsh_hv103 = element("view");
				prop(__nsh_hv103, "testID", "uhf-guide-" + n);
				prop(__nsh_hv103, "accessible", true);
				bindProp(__nsh_hv103, "role", () => row.select ? "button" : void 0);
				bindProp(__nsh_hv103, "accessibilityLabel", () => gJoin([
					row.channel,
					item.title,
					item.timeSpan
				]) || "Unavailable");
				bindProp(__nsh_hv103, "onPress", () => unlessPanned(row.select));
				bindProp(__nsh_hv103, "onContextMenu", () => row.menu);
				bindProp(__nsh_hv103, "onLongPress", () => unlessPanned(row.menu));
				prop(__nsh_hv103, "hoverStyle", { borderColor: "#FFFFFFBB" });
				prop(__nsh_hv103, "ref", (node) => {
					card = node;
				});
				prop(__nsh_hv103, "onLayout", settle);
				bindProp(__nsh_hv103, "style", () => ({
					width: cardWidth + 6,
					borderRadius: 15,
					borderWidth: 3,
					borderColor: row.focused && !browsingMenu ? gText : "transparent",
					backgroundColor: row.focused && !browsingMenu ? gText : "#242326",
					overflow: "hidden"
				}));
				const __nsh_hv104 = element("view");
				bindProp(__nsh_hv104, "testID", () => row.focused ? "uhf-home-focus" : void 0);
				prop(__nsh_hv104, "style", {
					padding: 9,
					gap: 2
				});
				insert(__nsh_hv104, [() => gLine(row.state === "unavailable" ? "Unavailable" : item.title || row.channel, 15, row.focused && !browsingMenu ? gInk : gText), () => gLine(item.title ? row.channel : "", 13, row.focused && !browsingMenu ? "#464446" : gMuted)]);
				append(__nsh_hv103, __nsh_hv104);
				insert(__nsh_hv103, () => gTile(row, cardWidth, cardWidth * .48), __nsh_hv104);
				return __nsh_hv103;
			})();
		}))]), () => part(({ current }) => [() => current?.next.title ? gLine(gJoin([
			"Next",
			current.next.timeSpan,
			current.next.title
		]), 16, gText) : null])]);
		append(__nsh_hv86, __nsh_hv87);
		append(__nsh_hv73, __nsh_hv86);
		insert(__nsh_hv73, () => part(({ f, height, wide, nav, openGuide, list, listID, addRef, listRef, menu }) => [() => wide && nav.length ? (() => {
			const __nsh_hv74 = element("scroll");
			prop(__nsh_hv74, "scrollbar", false);
			bindProp(__nsh_hv74, "style", () => ({
				width: navWidth(),
				flexShrink: 0,
				marginLeft: 18,
				marginVertical: 18
			}));
			const __nsh_hv75 = element("view");
			bindProp(__nsh_hv75, "style", () => ({
				minHeight: height - 36,
				backgroundColor: "#1F191ACC",
				borderColor: "#FFFFFF22",
				borderWidth: 1,
				borderRadius: 26,
				padding: 12,
				gap: menu.gap
			}));
			const __nsh_hv76 = element("view");
			bindProp(__nsh_hv76, "style", () => ({
				flexDirection: "row",
				alignItems: "center",
				justifyContent: "space-between",
				paddingHorizontal: 18,
				paddingVertical: menu.head
			}));
			const __nsh_hv77 = element("text");
			prop(__nsh_hv77, "style", {
				fontSize: 24,
				fontWeight: "900",
				color: gText
			});
			const __nsh_hv78 = text("PATINA");
			append(__nsh_hv77, __nsh_hv78);
			append(__nsh_hv76, __nsh_hv77);
			insert(__nsh_hv76, () => gLine(f.time, 15));
			const __nsh_hv79 = element("view");
			prop(__nsh_hv79, "accessible", true);
			prop(__nsh_hv79, "role", "button");
			prop(__nsh_hv79, "accessibilityLabel", "Home");
			prop(__nsh_hv79, "testID", "uhf-home-reset");
			bindProp(__nsh_hv79, "onPress", () => f.home);
			prop(__nsh_hv79, "hoverStyle", { opacity: .84 });
			bindProp(__nsh_hv79, "style", () => ({
				height: menu.row,
				minHeight: 44,
				borderRadius: 34,
				paddingHorizontal: 18,
				backgroundColor: "#FFFFFF18",
				flexDirection: "row",
				gap: 16,
				alignItems: "center"
			}));
			insert(__nsh_hv79, [() => gLine("⌂", 23, gText), () => gLine("Home", menu.text, gText)]);
			append(__nsh_hv75, __nsh_hv76);
			append(__nsh_hv75, __nsh_hv79);
			insert(__nsh_hv75, [() => nav.map((item, n) => {
				const active = f.destinationFocus === n + 1;
				const reveal = gReveal(active);
				const color = active ? gInk : "#E1DCDB";
				const button = (() => {
					const __nsh_hv80 = element("view");
					prop(__nsh_hv80, "accessible", true);
					prop(__nsh_hv80, "role", "button");
					prop(__nsh_hv80, "testID", "uhf-home-nav-" + n);
					bindProp(__nsh_hv80, "accessibilityLabel", () => item.label);
					bindProp(__nsh_hv80, "onPress", () => item.selected ? openGuide : item.run);
					((__nsh_ho, __nsh_hk) => ref(__nsh_ho[__nsh_hk], __nsh_hv80) || (__nsh_ho[__nsh_hk] = __nsh_hv80))(reveal, "ref");
					bindProp(__nsh_hv80, "onLayout", () => reveal.onLayout);
					prop(__nsh_hv80, "hoverStyle", { opacity: .76 });
					bindProp(__nsh_hv80, "style", () => ({
						backgroundColor: active ? gText : "transparent",
						flexDirection: "row",
						alignItems: "center",
						gap: 12,
						height: menu.row,
						minHeight: 44,
						borderRadius: 34,
						paddingHorizontal: 18
					}));
					const __nsh_hv81 = element("image");
					bindProp(__nsh_hv81, "src", () => item.icon);
					prop(__nsh_hv81, "style", {
						width: 20,
						height: 20,
						tintColor: color
					});
					const __nsh_hv82 = element("view");
					prop(__nsh_hv82, "testID", active ? "uhf-nav-focus" : void 0);
					prop(__nsh_hv82, "style", {
						flex: 1,
						minWidth: 0
					});
					insert(__nsh_hv82, () => gLine(item.label, menu.text, color));
					append(__nsh_hv80, __nsh_hv81);
					append(__nsh_hv80, __nsh_hv82);
					return __nsh_hv80;
				})();
				return n === 0 ? (() => {
					const __nsh_hv83 = element("view");
					bindProp(__nsh_hv83, "style", () => ({ gap: menu.gap }));
					insert(__nsh_hv83, [button, () => list ? (() => {
						const __nsh_hv84 = element("view");
						prop(__nsh_hv84, "testID", listID);
						prop(__nsh_hv84, "accessible", true);
						prop(__nsh_hv84, "role", "button");
						bindProp(__nsh_hv84, "accessibilityLabel", () => list.label);
						bindProp(__nsh_hv84, "onPress", () => list.run);
						((__nsh_ho, __nsh_hk) => ref(__nsh_ho[__nsh_hk], __nsh_hv84) || (__nsh_ho[__nsh_hk] = __nsh_hv84))(listRef, "ref");
						bindProp(__nsh_hv84, "onLayout", () => listRef.onLayout);
						prop(__nsh_hv84, "hoverStyle", { opacity: .76 });
						bindProp(__nsh_hv84, "style", () => ({
							flexDirection: "row",
							alignItems: "center",
							gap: 12,
							minHeight: 44,
							height: menu.row,
							paddingHorizontal: 18,
							borderRadius: 28,
							backgroundColor: f.listFocus ? gText : "transparent"
						}));
						insert(__nsh_hv84, [() => gLine(f.favorites?.run ? "♥" : "☷", 21, f.listFocus ? gInk : gText), () => gLine(list.label, menu.text, f.listFocus ? gInk : gText)]);
						return __nsh_hv84;
					})() : null]);
					return __nsh_hv83;
				})() : button;
			}), () => f.addPlaylist ? (() => {
				const __nsh_hv85 = element("view");
				prop(__nsh_hv85, "testID", "uhf-add-playlist");
				prop(__nsh_hv85, "accessible", true);
				prop(__nsh_hv85, "role", "button");
				bindProp(__nsh_hv85, "accessibilityLabel", () => f.addPlaylist.label);
				bindProp(__nsh_hv85, "onPress", () => f.addPlaylist.run);
				((__nsh_ho, __nsh_hk) => ref(__nsh_ho[__nsh_hk], __nsh_hv85) || (__nsh_ho[__nsh_hk] = __nsh_hv85))(addRef, "ref");
				bindProp(__nsh_hv85, "onLayout", () => addRef.onLayout);
				prop(__nsh_hv85, "hoverStyle", { opacity: .76 });
				bindProp(__nsh_hv85, "style", () => ({
					flexDirection: "row",
					alignItems: "center",
					gap: 12,
					minHeight: 44,
					height: menu.row,
					paddingHorizontal: 18,
					borderRadius: 28,
					backgroundColor: f.addPlaylist.focused ? gText : "transparent"
				}));
				insert(__nsh_hv85, [() => gLine("＋", 20, f.addPlaylist.focused ? gInk : gText), () => gLine(f.addPlaylist.label, menu.text, f.addPlaylist.focused ? gInk : gText)]);
				return __nsh_hv85;
			})() : null]);
			append(__nsh_hv74, __nsh_hv75);
			return __nsh_hv74;
		})() : null]), __nsh_hv86);
		append(__nsh_hv71, __nsh_hv72);
		append(__nsh_hv71, __nsh_hv73);
		insert(__nsh_hv71, () => part(({ current }) => mPhoto(current?.channel ? gHash(current.channel) % 7 : 0, ["linear-gradient(to bottom, #15090122 0%, #18080255 38%, #060508ED 77%, #060508 100%)", "linear-gradient(to right, #130909B0 0%, #29140B66 48%, #13050900 100%)"])), __nsh_hv73);
		insert(__nsh_hv71, () => part(({ f, width, height, wide, current, nav, cardWidth, short, heroHeight, listing, title, openGuide, browsingMenu, list, listID, addRef, listRef }) => [() => !wide && nav.length ? (() => {
			const __nsh_hv105 = element("scroll");
			prop(__nsh_hv105, "horizontal", true);
			prop(__nsh_hv105, "scrollbar", false);
			prop(__nsh_hv105, "testID", "uhf-home-tabs");
			prop(__nsh_hv105, "style", {
				height: 76,
				flexShrink: 0,
				backgroundColor: "#141417F5",
				borderTopWidth: 1,
				borderColor: "#FFFFFF1F"
			});
			prop(__nsh_hv105, "contentStyle", {
				paddingHorizontal: 10,
				paddingVertical: 8,
				gap: 4,
				flexDirection: "row"
			});
			insert(__nsh_hv105, [
				() => compactTab("uhf-home-reset", "Home", "⌂", f.home, false, !browsingMenu),
				() => nav.map((item, n) => {
					const tab = compactTab("uhf-home-nav-" + n, item.label, (() => {
						const __nsh_hv106 = element("image");
						bindProp(__nsh_hv106, "src", () => item.icon);
						bindProp(__nsh_hv106, "style", () => ({
							width: 21,
							height: 21,
							tintColor: f.destinationFocus === n + 1 ? gInk : gText
						}));
						return __nsh_hv106;
					})(), item.selected ? openGuide : item.run, f.destinationFocus === n + 1);
					return n === 0 && list ? (() => {
						const __nsh_hv107 = element("view");
						prop(__nsh_hv107, "style", {
							flexDirection: "row",
							gap: 4
						});
						insert(__nsh_hv107, [tab, () => compactTab(listID, list.label, f.favorites?.run ? "♥" : "☷", list.run, !!f.listFocus)]);
						return __nsh_hv107;
					})() : tab;
				}),
				() => f.addPlaylist ? compactTab("uhf-add-playlist", f.addPlaylist.label || "Add playlist", "＋", f.addPlaylist.run, !!f.addPlaylist.focused) : null
			]);
			return __nsh_hv105;
		})() : null]));
		return __nsh_hv71;
	})();
}
function pictureSlot(f) {
	const { width, height } = windowSize();
	const { x, y, width: w, height: h } = f.preview;
	if (w > 0 && h > 0 && h < height * .75) return {
		x,
		y,
		width: w,
		height: h,
		corner: true
	};
	const own = width < 600 ? width - 24 : Math.min(width * .32, (height * .33 - 24) * 16 / 9);
	return {
		x: 12,
		y: 12,
		width: Math.round(own),
		height: Math.round(own * 9 / 16),
		corner: false
	};
}
function readSlot(read) {
	return computed((last) => {
		const next = pictureSlot(read());
		return last && last.x === next.x && last.y === next.y && last.width === next.width && last.height === next.height && last.corner === next.corner ? last : next;
	});
}
const slotBottom = (slot) => slot.y + slot.height + 12;
const besidePicture = (slot) => slot.width < windowSize().width * .6;
function aroundPicture(slot, playing, color, veil) {
	return () => {
		const { x, y, width, height, corner } = slot();
		if (!playing() || !corner) return (() => {
			const __nsh_hv108 = element("view");
			bindProp(__nsh_hv108, "style", () => ({
				...mFill,
				pointerEvents: "none",
				backgroundColor: playing() ? veil : color
			}));
			return __nsh_hv108;
		})();
		const fill = {
			position: "absolute",
			backgroundColor: color,
			pointerEvents: "none"
		};
		return [
			(() => {
				const __nsh_hv109 = element("view");
				prop(__nsh_hv109, "style", {
					...fill,
					top: 0,
					left: 0,
					right: 0,
					height: y
				});
				return __nsh_hv109;
			})(),
			(() => {
				const __nsh_hv110 = element("view");
				prop(__nsh_hv110, "style", {
					...fill,
					top: y,
					left: 0,
					width: x,
					height
				});
				return __nsh_hv110;
			})(),
			(() => {
				const __nsh_hv111 = element("view");
				prop(__nsh_hv111, "style", {
					...fill,
					top: y,
					left: x + width,
					right: 0,
					height
				});
				return __nsh_hv111;
			})(),
			(() => {
				const __nsh_hv112 = element("view");
				prop(__nsh_hv112, "style", {
					...fill,
					top: y + height,
					left: 0,
					right: 0,
					bottom: 0
				});
				return __nsh_hv112;
			})()
		];
	};
}
function pictureButton(read, slot) {
	const playing = computed(() => read().preview.playing);
	const focused = computed(() => read().preview.focused);
	return (() => {
		const __nsh_hv113 = element("view");
		prop(__nsh_hv113, "testID", "uhf-picture");
		bindProp(__nsh_hv113, "style", () => ({
			position: "absolute",
			left: slot().x,
			top: slot().y,
			width: slot().width,
			height: slot().height,
			borderWidth: focused() ? 3 : 0,
			borderColor: gText,
			alignItems: "center",
			justifyContent: "center",
			backgroundColor: playing() ? "transparent" : "#1D1D26"
		}));
		insert(__nsh_hv113, [() => playing() ? null : gLine("Nothing playing", 15), () => offerHit("uhf-picture-open", () => read().preview.open, () => "Back to the player", 0, () => ({
			disabled: !read().preview.open,
			selected: false
		}))]);
		return __nsh_hv113;
	})();
}
function railButton(item, keys, hit) {
	const selected = computed(() => !!item()?.selected);
	const focused = computed(() => !!item()?.focused);
	const icon = computed(() => item()?.icon);
	let node = null;
	let laidOut = false;
	const reveal = () => {
		if (focused() && laidOut) node?.reveal({
			horizontal: "nearest",
			vertical: "nearest",
			animated: false
		});
	};
	effect(reveal);
	const rest = () => focused() ? gText : selected() ? "#F03255" : "#FFFFFF10";
	return (() => {
		const __nsh_hv114 = element("view");
		prop(__nsh_hv114, "ref", (v) => {
			node = v;
			if (!v) laidOut = false;
		});
		prop(__nsh_hv114, "onLayout", () => {
			laidOut = true;
			reveal();
		});
		bindProp(__nsh_hv114, "testID", () => focused() ? "uhf-rail-focus" : void 0);
		bindProp(__nsh_hv114, "hoverStyle", () => ({ backgroundColor: keys() || focused() ? rest() : "#FFFFFF44" }));
		bindProp(__nsh_hv114, "style", () => ({
			height: 46,
			flexShrink: 0,
			alignItems: "center",
			justifyContent: "center",
			borderRadius: 25,
			backgroundColor: rest()
		}));
		insert(__nsh_hv114, [() => {
			const src = icon();
			return src ? (() => {
				const __nsh_hv115 = element("image");
				prop(__nsh_hv115, "src", src);
				bindProp(__nsh_hv115, "style", () => ({
					width: 19,
					height: 19,
					tintColor: focused() ? gInk : gText
				}));
				return __nsh_hv115;
			})() : null;
		}, hit]);
		return __nsh_hv114;
	})();
}
function railFrame(count, bottom, draw, gap) {
	const all = Array.from({ length: count }, (_, n) => n);
	return (() => {
		const __nsh_hv116 = element("scroll");
		prop(__nsh_hv116, "testID", "uhf-rail");
		prop(__nsh_hv116, "scrollbar", false);
		prop(__nsh_hv116, "style", {
			width: 76,
			flexShrink: 0,
			backgroundColor: "#09090D"
		});
		prop(__nsh_hv116, "contentStyle", {
			paddingHorizontal: 12,
			paddingVertical: gap,
			gap,
			minHeight: "100%"
		});
		const __nsh_hv117 = element("view");
		prop(__nsh_hv117, "style", { flex: 1 });
		append(__nsh_hv116, __nsh_hv117);
		insert(__nsh_hv116, () => all.filter((n) => !bottom(n)).map(draw), __nsh_hv117);
		insert(__nsh_hv116, () => all.filter(bottom).map(draw));
		return __nsh_hv116;
	})();
}
function liveNavItem(read, n, keys) {
	const item = () => {
		const f = read(), entry = f.navigation?.[n];
		return entry && {
			...entry,
			focused: f.destinationFocus === n + 1
		};
	};
	const selected = computed(() => !!item()?.selected);
	const run = () => selected() ? read().now.run : item()?.run;
	return railButton(item, keys, offerHit("uhf-schedule-nav-" + n, run, () => item()?.label || "", 25, () => ({
		disabled: !run(),
		selected: selected()
	}), "tab"));
}
function scheduleNav(read, wide) {
	const count = computed(() => read().navigation?.length || 0);
	const last = computed(() => (read().navigation ?? []).map((item) => item.bottom ? 1 : 0).join(""));
	const keys = computed(() => read().keys);
	const shown = computed(() => count() > 0 && (wide || !!read().destinationFocus));
	return () => {
		const bottom = last();
		return shown() ? railFrame(count(), (n) => bottom[n] === "1", (n) => liveNavItem(read, n, keys), 6) : null;
	};
}
function scheduleTools(read, wide) {
	const keys = computed(() => read().keys);
	const pill = (id, text, run, name = text, step = false) => livePill({
		keys,
		id,
		label: () => text,
		run,
		name: () => name,
		step
	});
	return (() => {
		const __nsh_hv118 = element("scroll");
		prop(__nsh_hv118, "horizontal", true);
		prop(__nsh_hv118, "style", {
			height: 50,
			flexShrink: 0
		});
		prop(__nsh_hv118, "contentStyle", {
			flexDirection: "row",
			alignItems: "center",
			gap: 7
		});
		insert(__nsh_hv118, [
			() => livePill({
				keys,
				id: "uhf-guide-groups",
				label: () => (read().groups.label || "Channels") + "  ▾",
				run: () => read().groups.run
			}),
			() => liveControl(keys, "uhf-schedule-favorites", () => read().favorites, "Favorites", true),
			() => liveControl(keys, "uhf-schedule-all", () => read().allChannels, "All channels", true),
			() => pill("uhf-guide-preview", wide ? "▶   Player" : "▶", () => read().preview.open, "Player", true),
			() => livePill({
				keys,
				id: "uhf-guide-now",
				label: () => "Now",
				run: () => read().now.run,
				state: () => read().now
			}),
			() => wide ? liveControl(keys, "uhf-guide-menu", () => read().menu, "Options") : livePill({
				keys,
				id: "uhf-guide-menu",
				label: () => "•••",
				run: () => read().menu.run,
				name: () => read().menu.label || "Options",
				step: true
			})
		]);
		return __nsh_hv118;
	})();
}
const rColors = {
	bg: "#000000",
	surface: "#161618",
	card: "#1C1C1E",
	cardFocused: "#FFFFFF",
	cardFocusedText: "#000000",
	cardFocusedSub: "#3A3A3C",
	border: "#2C2C2E",
	borderSubtle: "#1F1F22",
	pillResting: "#2C2C2E",
	pillActive: "#FFFFFF",
	pillActiveInk: "#000000",
	danger: "#D9303E",
	dangerFocused: "#FF453A",
	text: "#FFFFFF",
	secondary: "#A1A1AA",
	muted: "#71717A",
	errorBg: "#2C1215",
	errorBorder: "#8F242F",
	errorText: "#FF9AA2",
	noticeBg: "#161618",
	noticeAccent: "#FFFFFF"
};
function rFormatMeta(durationSecs, capturedMib) {
	const parts = [];
	if (durationSecs > 0) {
		const mins = Math.max(1, Math.round(durationSecs / 60));
		parts.push(mins >= 60 ? `${Math.floor(mins / 60)}h ${mins % 60}m` : `${mins}m`);
	}
	if (typeof capturedMib === "number" && capturedMib > 0) parts.push(capturedMib >= 1024 ? `${(capturedMib / 1024).toFixed(1)} GB` : `${Math.round(capturedMib)} MB`);
	return parts.join(" · ");
}
function rPill({ id, label, accessibleName, run, focused, selected, destructive, compact, onLight }) {
	if (!run && !label) return null;
	const reveal = rAfterLayout(focused);
	const active = Boolean(focused);
	const bg = destructive ? focused ? rColors.dangerFocused : rColors.danger : active ? rColors.pillActive : onLight ? "#E5E5EA" : selected ? "#57575E" : rColors.pillResting;
	const ink = destructive ? "#FFFFFF" : active ? rColors.pillActiveInk : onLight ? run ? "#000000" : "#71717A" : run ? rColors.text : rColors.muted;
	const borderColor = destructive ? focused ? "#FFFFFF" : rColors.danger : active ? rColors.pillActive : onLight ? "#D1D1D6" : rColors.border;
	return (() => {
		const __nsh_hv119 = element("view");
		prop(__nsh_hv119, "testID", id);
		prop(__nsh_hv119, "accessible", true);
		prop(__nsh_hv119, "role", "button");
		prop(__nsh_hv119, "accessibilityLabel", accessibleName ?? label);
		prop(__nsh_hv119, "accessibilityState", {
			disabled: !run,
			selected: !!selected
		});
		prop(__nsh_hv119, "onPress", run);
		prop(__nsh_hv119, "hoverStyle", run ? { opacity: .84 } : void 0);
		((__nsh_ho, __nsh_hk) => ref(__nsh_ho[__nsh_hk], __nsh_hv119) || (__nsh_ho[__nsh_hk] = __nsh_hv119))(reveal, "ref");
		bindProp(__nsh_hv119, "onLayout", () => reveal.onLayout);
		prop(__nsh_hv119, "style", {
			minHeight: compact ? 44 : 46,
			minWidth: 44,
			maxWidth: "100%",
			flexShrink: 0,
			paddingHorizontal: compact ? 10 : 18,
			paddingVertical: compact ? 6 : 9,
			borderWidth: 2,
			borderRadius: 999,
			borderColor,
			backgroundColor: bg,
			justifyContent: "center",
			alignItems: "center"
		});
		const __nsh_hv120 = element("text");
		prop(__nsh_hv120, "style", {
			color: ink,
			fontSize: compact ? 14 : 16,
			fontWeight: active || selected || destructive ? "700" : "600",
			numberOfLines: 1,
			textOverflow: "ellipsis"
		});
		insert(__nsh_hv120, destructive ? "! " + label : label);
		append(__nsh_hv119, __nsh_hv120);
		return __nsh_hv119;
	})();
}
function rControl(id, control, fallback) {
	if (!control) return null;
	return rPill({
		id,
		label: control.label || (control.run ? fallback || "Action" : ""),
		run: control.run,
		focused: control.focused,
		selected: control.selected,
		destructive: control.destructive
	});
}
function renderRecordings(f) {
	const id = "uhf-recordings";
	const { width, height } = windowSize();
	const compact = width < 720;
	const gutter = compact ? 12 : 28;
	const panel = f.focusedTitle || f.focusedStatus || f.actions.length ? (() => {
		const __nsh_hv121 = element("view");
		bindProp(__nsh_hv121, "style", () => ({
			backgroundColor: rColors.card,
			borderWidth: 1,
			borderColor: rColors.border,
			borderRadius: 20,
			padding: compact ? 12 : 20,
			gap: 14
		}));
		insert(__nsh_hv121, [() => f.focusedTitle || f.focusedStatus ? (() => {
			const __nsh_hv122 = element("view");
			prop(__nsh_hv122, "style", { gap: 4 });
			insert(__nsh_hv122, [() => f.focusedTitle ? (() => {
				const __nsh_hv123 = element("text");
				prop(__nsh_hv123, "accessible", true);
				prop(__nsh_hv123, "role", "header");
				bindProp(__nsh_hv123, "style", () => ({
					color: rColors.text,
					fontSize: compact ? 19 : 24,
					fontWeight: "800",
					numberOfLines: 2
				}));
				insert(__nsh_hv123, () => f.focusedTitle);
				return __nsh_hv123;
			})() : null, () => f.focusedStatus ? (() => {
				const __nsh_hv124 = element("text");
				bindProp(__nsh_hv124, "style", () => ({
					color: rColors.secondary,
					fontSize: 15
				}));
				insert(__nsh_hv124, () => f.focusedStatus);
				return __nsh_hv124;
			})() : null]);
			return __nsh_hv122;
		})() : null, () => f.actions.length ? (() => {
			const __nsh_hv125 = element("view");
			prop(__nsh_hv125, "style", {
				flexDirection: "row",
				flexWrap: "wrap",
				gap: 10
			});
			insert(__nsh_hv125, () => f.actions.map((action, index) => rControl(id + "-action-" + index, action)));
			return __nsh_hv125;
		})() : null]);
		return __nsh_hv121;
	})() : null;
	const sidePanel = !!panel && width >= 1080;
	const inlineIndex = panel && !sidePanel ? f.items.findIndex((item) => item.focused && (!f.focusedTitle || item.title === f.focusedTitle)) : -1;
	const range = f.items.length ? `${f.offset + 1}–${f.offset + f.items.length}` : "";
	const countSummary = [range && f.total > 0 ? `${range} of ${f.total}` : range, f.active ? `${f.active} recording` : ""].filter(Boolean).join(" · ");
	return (() => {
		const __nsh_hv126 = element("view");
		bindProp(__nsh_hv126, "testID", () => "uhf-" + f.kind);
		bindProp(__nsh_hv126, "style", () => ({
			height,
			flexShrink: 0,
			backgroundColor: rColors.bg
		}));
		const __nsh_hv127 = element("view");
		bindProp(__nsh_hv127, "style", () => ({
			flexDirection: "row",
			flexWrap: "wrap",
			alignItems: "flex-start",
			paddingLeft: backLeft,
			paddingRight: gutter,
			paddingTop: backTop,
			paddingBottom: compact || height < 540 ? 6 : 16,
			gap: compact ? 6 : 16,
			borderBottomWidth: 1,
			borderColor: rColors.borderSubtle,
			backgroundColor: rColors.bg
		}));
		const __nsh_hv128 = element("view");
		prop(__nsh_hv128, "style", {
			flexGrow: 1,
			flexBasis: compact ? 120 : 200,
			minWidth: 0,
			gap: 3
		});
		const __nsh_hv129 = element("text");
		prop(__nsh_hv129, "accessible", true);
		prop(__nsh_hv129, "role", "header");
		bindProp(__nsh_hv129, "style", () => ({
			color: rColors.text,
			fontSize: compact ? 23 : 34,
			fontWeight: "800",
			numberOfLines: 1
		}));
		insert(__nsh_hv129, () => f.title || "Recordings");
		append(__nsh_hv128, __nsh_hv129);
		insert(__nsh_hv128, () => countSummary ? (() => {
			const __nsh_hv130 = element("text");
			bindProp(__nsh_hv130, "style", () => ({
				color: rColors.secondary,
				fontSize: 15,
				fontWeight: "500",
				numberOfLines: 1
			}));
			insert(__nsh_hv130, countSummary);
			return __nsh_hv130;
		})() : null);
		append(__nsh_hv127, __nsh_hv128);
		insert(__nsh_hv127, () => backChevron(id + "-close", f.close.run), __nsh_hv128);
		insert(__nsh_hv127, () => f.previousPage || f.nextPage || f.returnToPlayer ? (() => {
			const __nsh_hv131 = element("view");
			prop(__nsh_hv131, "style", {
				width: compact ? "100%" : void 0,
				maxWidth: "100%",
				flexDirection: "row",
				flexWrap: "wrap",
				alignItems: "center",
				gap: 8
			});
			insert(__nsh_hv131, [
				() => f.previousPage ? rPill({
					id: id + "-previous",
					label: "‹ Previous",
					run: f.previousPage,
					compact: true
				}) : null,
				() => f.nextPage ? rPill({
					id: id + "-next",
					label: "Next ›",
					run: f.nextPage,
					compact: true
				}) : null,
				() => rControl(id + "-return", f.returnToPlayer, "Return to player")
			]);
			return __nsh_hv131;
		})() : null);
		const __nsh_hv132 = element("view");
		prop(__nsh_hv132, "style", {
			flex: 1,
			minHeight: 0,
			flexDirection: "row"
		});
		const __nsh_hv133 = element("scroll");
		prop(__nsh_hv133, "style", {
			flex: 1,
			minWidth: 0,
			minHeight: 0
		});
		prop(__nsh_hv133, "contentStyle", {
			paddingHorizontal: gutter,
			paddingVertical: compact ? 10 : 20,
			gap: 16
		});
		const __nsh_hv145 = element("view");
		prop(__nsh_hv145, "style", { gap: 10 });
		insert(__nsh_hv145, () => f.items.map((item, index) => {
			const context = [
				item.statusLabel,
				item.channelName,
				item.dateLabel,
				item.timeSpan
			].filter(Boolean).join(" · ");
			const techMeta = rFormatMeta(item.durationSecs, item.capturedMib);
			const subtitle = [
				item.channelName,
				item.dateLabel,
				item.timeSpan,
				techMeta
			].filter(Boolean).join(" · ");
			const itemId = id + "-" + index;
			const reveal = rAfterLayout(item.focused);
			const tileBg = rJewelColor(item.channelName || item.title);
			const initials = rInitials(item.channelName || item.title);
			const tone = rStatusTone(item.statusKind, item.playing, item.busy, item.focused);
			const inline = index === inlineIndex;
			const row = (() => {
				const __nsh_hv146 = element("view");
				prop(__nsh_hv146, "ref", inline ? void 0 : reveal.ref);
				bindProp(__nsh_hv146, "onLayout", () => inline ? void 0 : reveal.onLayout);
				bindProp(__nsh_hv146, "style", () => ({
					flexDirection: "row",
					alignItems: "center",
					gap: compact ? 6 : 14,
					paddingHorizontal: compact ? 8 : 14,
					paddingVertical: 12,
					borderRadius: 16,
					borderWidth: 2,
					borderColor: item.focused ? rColors.cardFocused : rColors.borderSubtle,
					backgroundColor: item.focused ? rColors.cardFocused : rColors.card
				}));
				const __nsh_hv147 = element("view");
				prop(__nsh_hv147, "testID", itemId);
				prop(__nsh_hv147, "accessible", true);
				bindProp(__nsh_hv147, "role", () => item.select ? "button" : void 0);
				bindProp(__nsh_hv147, "accessibilityLabel", () => context ? item.title + ", " + context : item.title);
				bindProp(__nsh_hv147, "onPress", () => item.select);
				bindProp(__nsh_hv147, "hoverStyle", () => item.select ? { opacity: .84 } : void 0);
				prop(__nsh_hv147, "style", {
					flex: 1,
					minWidth: 0,
					minHeight: 56,
					flexDirection: "row",
					alignItems: "center",
					gap: compact ? 8 : 16
				});
				const __nsh_hv148 = element("view");
				prop(__nsh_hv148, "style", {
					width: compact ? 42 : 64,
					height: 46,
					borderRadius: 11,
					backgroundColor: tileBg,
					justifyContent: "center",
					alignItems: "center",
					flexShrink: 0
				});
				const __nsh_hv149 = element("text");
				prop(__nsh_hv149, "style", {
					color: "#FFFFFF",
					fontSize: 16,
					fontWeight: "800",
					numberOfLines: 1
				});
				insert(__nsh_hv149, initials);
				append(__nsh_hv148, __nsh_hv149);
				const __nsh_hv150 = element("view");
				prop(__nsh_hv150, "style", {
					flex: 1,
					minWidth: 0,
					gap: 4
				});
				const __nsh_hv151 = element("view");
				prop(__nsh_hv151, "style", {
					flexDirection: compact ? "column" : "row",
					alignItems: compact ? "flex-start" : "center",
					gap: compact ? 4 : 10
				});
				const __nsh_hv152 = element("text");
				bindProp(__nsh_hv152, "style", () => ({
					flex: compact ? void 0 : 1,
					minWidth: 0,
					maxWidth: "100%",
					color: item.focused ? rColors.cardFocusedText : rColors.text,
					fontSize: compact ? 17 : 19,
					fontWeight: "700",
					numberOfLines: compact ? 2 : 1,
					textOverflow: "ellipsis"
				}));
				insert(__nsh_hv152, () => item.title);
				append(__nsh_hv151, __nsh_hv152);
				insert(__nsh_hv151, () => item.statusLabel ? (() => {
					const __nsh_hv153 = element("view");
					bindProp(__nsh_hv153, "style", () => ({
						flexDirection: "row",
						alignItems: "center",
						gap: 6,
						paddingHorizontal: 11,
						paddingVertical: 4,
						borderRadius: 999,
						backgroundColor: tone.bg,
						maxWidth: compact ? "100%" : "48%",
						flexShrink: 0
					}));
					const __nsh_hv155 = element("text");
					bindProp(__nsh_hv155, "style", () => ({
						color: tone.ink,
						flexShrink: 1,
						textOverflow: "ellipsis",
						fontSize: 12,
						fontWeight: "700",
						numberOfLines: 1
					}));
					insert(__nsh_hv155, () => item.statusLabel);
					append(__nsh_hv153, __nsh_hv155);
					insert(__nsh_hv153, () => tone.dot ? (() => {
						const __nsh_hv154 = element("view");
						bindProp(__nsh_hv154, "style", () => ({
							width: 7,
							height: 7,
							borderRadius: 999,
							backgroundColor: tone.dot
						}));
						return __nsh_hv154;
					})() : null, __nsh_hv155);
					return __nsh_hv153;
				})() : null);
				append(__nsh_hv150, __nsh_hv151);
				insert(__nsh_hv150, [() => subtitle ? (() => {
					const __nsh_hv156 = element("text");
					bindProp(__nsh_hv156, "style", () => ({
						color: item.focused ? rColors.cardFocusedSub : rColors.secondary,
						fontSize: 14,
						fontWeight: "500",
						numberOfLines: 1
					}));
					insert(__nsh_hv156, subtitle);
					return __nsh_hv156;
				})() : null, () => item.reason ? (() => {
					const __nsh_hv157 = element("text");
					bindProp(__nsh_hv157, "style", () => ({
						color: item.focused ? rColors.cardFocusedSub : rColors.muted,
						fontSize: 13,
						numberOfLines: 1
					}));
					insert(__nsh_hv157, () => item.reason);
					return __nsh_hv157;
				})() : null]);
				append(__nsh_hv147, __nsh_hv148);
				append(__nsh_hv147, __nsh_hv150);
				append(__nsh_hv146, __nsh_hv147);
				insert(__nsh_hv146, () => item.options ? rPill({
					id: itemId + "-options",
					label: compact ? "•••" : "Options",
					accessibleName: "Options for " + item.title,
					run: item.options,
					compact: true,
					onLight: item.focused
				}) : null);
				return __nsh_hv146;
			})();
			return inline ? (() => {
				const __nsh_hv158 = element("view");
				((__nsh_ho, __nsh_hk) => ref(__nsh_ho[__nsh_hk], __nsh_hv158) || (__nsh_ho[__nsh_hk] = __nsh_hv158))(reveal, "ref");
				bindProp(__nsh_hv158, "onLayout", () => reveal.onLayout);
				prop(__nsh_hv158, "style", { gap: 6 });
				insert(__nsh_hv158, [row, panel]);
				return __nsh_hv158;
			})() : row;
		}));
		append(__nsh_hv133, __nsh_hv145);
		insert(__nsh_hv133, [
			() => f.error ? (() => {
				const __nsh_hv134 = element("view");
				bindProp(__nsh_hv134, "style", () => ({
					backgroundColor: rColors.errorBg,
					borderWidth: 1,
					borderColor: rColors.errorBorder,
					borderRadius: 16,
					paddingHorizontal: 18,
					paddingVertical: 14
				}));
				const __nsh_hv135 = element("text");
				bindProp(__nsh_hv135, "style", () => ({
					color: rColors.errorText,
					fontSize: 15,
					fontWeight: "600"
				}));
				insert(__nsh_hv135, () => f.error);
				append(__nsh_hv134, __nsh_hv135);
				return __nsh_hv134;
			})() : null,
			() => f.status || f.requirements ? (() => {
				const __nsh_hv136 = element("view");
				bindProp(__nsh_hv136, "style", () => ({
					backgroundColor: rColors.surface,
					borderWidth: 1,
					borderColor: rColors.borderSubtle,
					borderRadius: 16,
					paddingHorizontal: 18,
					paddingVertical: 14,
					gap: 4
				}));
				insert(__nsh_hv136, [() => f.status ? (() => {
					const __nsh_hv137 = element("text");
					bindProp(__nsh_hv137, "style", () => ({
						color: rColors.text,
						fontSize: 15,
						fontWeight: "600"
					}));
					insert(__nsh_hv137, () => f.status);
					return __nsh_hv137;
				})() : null, () => f.requirements ? (() => {
					const __nsh_hv138 = element("text");
					bindProp(__nsh_hv138, "style", () => ({
						color: rColors.secondary,
						fontSize: 14
					}));
					insert(__nsh_hv138, () => f.requirements);
					return __nsh_hv138;
				})() : null]);
				return __nsh_hv136;
			})() : null,
			() => f.notice ? (() => {
				const __nsh_hv139 = element("view");
				bindProp(__nsh_hv139, "style", () => ({
					flexDirection: "row",
					gap: 14,
					backgroundColor: rColors.noticeBg,
					borderWidth: 1,
					borderColor: rColors.border,
					borderRadius: 18,
					padding: 18
				}));
				const __nsh_hv140 = element("view");
				bindProp(__nsh_hv140, "style", () => ({
					width: 4,
					borderRadius: 999,
					backgroundColor: rColors.noticeAccent
				}));
				const __nsh_hv141 = element("view");
				prop(__nsh_hv141, "style", {
					flex: 1,
					minWidth: 0,
					gap: 6
				});
				const __nsh_hv142 = element("text");
				prop(__nsh_hv142, "accessible", true);
				prop(__nsh_hv142, "role", "header");
				bindProp(__nsh_hv142, "style", () => ({
					color: rColors.text,
					fontSize: 20,
					fontWeight: "700"
				}));
				insert(__nsh_hv142, () => f.notice.title);
				append(__nsh_hv141, __nsh_hv142);
				insert(__nsh_hv141, [() => f.notice.description ? (() => {
					const __nsh_hv143 = element("text");
					bindProp(__nsh_hv143, "style", () => ({
						color: rColors.secondary,
						fontSize: 15
					}));
					insert(__nsh_hv143, () => f.notice.description);
					return __nsh_hv143;
				})() : null, () => f.notice.lines.map((line) => line ? (() => {
					const __nsh_hv144 = element("text");
					bindProp(__nsh_hv144, "style", () => ({
						color: rColors.text,
						fontSize: 14
					}));
					insert(__nsh_hv144, line);
					return __nsh_hv144;
				})() : null)]);
				append(__nsh_hv139, __nsh_hv140);
				append(__nsh_hv139, __nsh_hv141);
				return __nsh_hv139;
			})() : null,
			!sidePanel && inlineIndex < 0 ? panel : null
		], __nsh_hv145);
		insert(__nsh_hv133, () => !f.items.length ? (() => {
			const __nsh_hv159 = element("view");
			bindProp(__nsh_hv159, "style", () => ({
				backgroundColor: rColors.surface,
				borderWidth: 1,
				borderColor: rColors.borderSubtle,
				borderRadius: 20,
				padding: 36,
				alignItems: "center",
				justifyContent: "center"
			}));
			const __nsh_hv160 = element("text");
			bindProp(__nsh_hv160, "style", () => ({
				color: rColors.secondary,
				fontSize: 17,
				fontWeight: "500"
			}));
			insert(__nsh_hv160, () => f.emptyMessage || "No recordings in this view");
			append(__nsh_hv159, __nsh_hv160);
			return __nsh_hv159;
		})() : null);
		append(__nsh_hv132, __nsh_hv133);
		insert(__nsh_hv132, () => sidePanel ? (() => {
			const __nsh_hv161 = element("scroll");
			prop(__nsh_hv161, "style", {
				width: 340,
				flexShrink: 0,
				minHeight: 0
			});
			prop(__nsh_hv161, "contentStyle", {
				paddingVertical: 20,
				paddingRight: gutter
			});
			insert(__nsh_hv161, panel);
			return __nsh_hv161;
		})() : null);
		append(__nsh_hv126, __nsh_hv127);
		append(__nsh_hv126, __nsh_hv132);
		return __nsh_hv126;
	})();
}
function gHeading(read, wide, theme, drift, measure) {
	return (() => {
		const __nsh_hv162 = element("view");
		prop(__nsh_hv162, "style", {
			height: 30,
			flexShrink: 0,
			flexDirection: "row",
			alignItems: "center",
			gap: columnGap
		});
		const __nsh_hv163 = element("view");
		bindProp(__nsh_hv163, "style", () => ({ width: stationWidth(wide) }));
		const __nsh_hv164 = element("text");
		prop(__nsh_hv164, "style", {
			fontSize: 14,
			color: gText,
			numberOfLines: 1,
			textOverflow: "ellipsis"
		});
		insert(__nsh_hv164, () => read().time || "Channel");
		append(__nsh_hv163, __nsh_hv164);
		const __nsh_hv165 = element("view");
		prop(__nsh_hv165, "onLayout", (e) => measure(e.bounds.size.width));
		prop(__nsh_hv165, "style", {
			flex: 1,
			minWidth: 0,
			overflow: "hidden"
		});
		const __nsh_hv166 = element("view");
		prop(__nsh_hv166, "testID", "uhf-time");
		prop(__nsh_hv166, "accessible", true);
		prop(__nsh_hv166, "role", "adjustable");
		prop(__nsh_hv166, "accessibilityLabel", "Guide time");
		bindProp(__nsh_hv166, "accessibilityValue", () => ({ text: read().time || "" }));
		prop(__nsh_hv166, "accessibilityActions", [
			{ name: "increment" },
			{ name: "decrement" },
			{
				name: "more",
				label: "More channels"
			},
			{
				name: "previous",
				label: "Previous channels"
			}
		]);
		prop(__nsh_hv166, "onAccessibilityAction", (e) => {
			const f = read();
			const run = {
				increment: f.later,
				decrement: f.earlier,
				more: f.rowsDown,
				previous: f.rowsUp
			}[e.actionName];
			run?.();
		});
		bindProp(__nsh_hv166, "style", () => ({
			flexDirection: "row",
			left: drift()
		}));
		insert(__nsh_hv166, () => airRuler(() => read().time || "", wide, theme));
		append(__nsh_hv165, __nsh_hv166);
		const __nsh_hv167 = element("view");
		prop(__nsh_hv167, "style", { width: menuWidth });
		append(__nsh_hv162, __nsh_hv163);
		append(__nsh_hv162, __nsh_hv165);
		append(__nsh_hv162, __nsh_hv167);
		return __nsh_hv162;
	})();
}
const devicePixels = (points) => Math.max(1, Math.round(points * pixelRatio())) / pixelRatio();
function airRuler(time, wide, theme) {
	const scale = computed(() => airScale(time(), wide));
	const dot = 7;
	return (() => {
		const __nsh_hv168 = element("view");
		prop(__nsh_hv168, "testID", "uhf-ruler");
		bindProp(__nsh_hv168, "style", () => ({
			flex: 1,
			minWidth: 0,
			height: theme().bodySize + 12,
			pointerEvents: "none",
			overflow: "hidden"
		}));
		const __nsh_hv171 = element("view");
		prop(__nsh_hv171, "testID", "uhf-ruler-cursor");
		bindProp(__nsh_hv171, "style", () => ({
			position: "absolute",
			bottom: 0,
			height: dot,
			width: dot,
			borderRadius: dot / 2,
			left: scale().at(scale().lead),
			marginLeft: scale().lead ? (devicePixels(2) - dot) / 2 : 0,
			backgroundColor: nowColor
		}));
		append(__nsh_hv168, __nsh_hv171);
		insert(__nsh_hv168, () => scale().halves.map((offset, i) => (() => {
			const __nsh_hv169 = element("view");
			prop(__nsh_hv169, "testID", "uhf-ruler-tick-" + i);
			bindProp(__nsh_hv169, "style", () => ({
				position: "absolute",
				top: 0,
				left: scale().at(offset),
				width: scale().at(30)
			}));
			const __nsh_hv170 = element("text");
			bindProp(__nsh_hv170, "style", () => ({
				color: theme().text,
				fontSize: theme().bodySize,
				fontWeight: "600",
				numberOfLines: 1,
				textOverflow: "ellipsis"
			}));
			insert(__nsh_hv170, () => scale().label(offset));
			append(__nsh_hv169, __nsh_hv170);
			return __nsh_hv169;
		})()), __nsh_hv171);
		return __nsh_hv168;
	})();
}
function airLines(time, wide, drift) {
	const scale = computed(() => airScale(time(), wide));
	const halves = computed(() => scale().halves.filter((offset) => Math.abs(offset - scale().lead) > 2));
	return (() => {
		const __nsh_hv172 = element("view");
		prop(__nsh_hv172, "testID", "uhf-lines");
		prop(__nsh_hv172, "accessibilityElementsHidden", true);
		bindProp(__nsh_hv172, "style", () => ({
			position: "absolute",
			top: 0,
			bottom: 0,
			left: stationWidth(wide) + columnGap,
			right: 50,
			overflow: "hidden",
			pointerEvents: "none"
		}));
		const __nsh_hv173 = element("view");
		bindProp(__nsh_hv173, "style", () => ({
			flex: 1,
			left: drift()
		}));
		const __nsh_hv175 = element("view");
		prop(__nsh_hv175, "testID", "uhf-now-line");
		bindProp(__nsh_hv175, "style", () => ({
			position: "absolute",
			top: 0,
			bottom: 0,
			width: devicePixels(2),
			left: scale().at(scale().lead),
			backgroundColor: nowColor
		}));
		append(__nsh_hv173, __nsh_hv175);
		insert(__nsh_hv173, () => halves().map((offset) => (() => {
			const __nsh_hv174 = element("view");
			prop(__nsh_hv174, "testID", "uhf-line-" + offset);
			bindProp(__nsh_hv174, "style", () => ({
				position: "absolute",
				top: 0,
				bottom: 0,
				width: devicePixels(1),
				left: scale().at(offset),
				backgroundColor: "#FFFFFF2E"
			}));
			return __nsh_hv174;
		})()), __nsh_hv175);
		append(__nsh_hv172, __nsh_hv173);
		return __nsh_hv172;
	})();
}
function airCells(row, index, time, wide, theme) {
	const scale = computed(() => airScale(time(), wide));
	const focused = computed(() => !!row()?.focused);
	const text = {
		numberOfLines: 1,
		textOverflow: "ellipsis"
	};
	const cell = ({ kind, part }) => {
		const length = part.end - part.start;
		const picked = () => kind === "current" && focused();
		return (() => {
			const __nsh_hv176 = element("view");
			prop(__nsh_hv176, "testID", "uhf-airtime-" + index + "-" + kind);
			bindProp(__nsh_hv176, "style", () => ({
				position: "absolute",
				top: 5,
				bottom: 5,
				left: scale().at(part.start),
				width: scale().at(length),
				paddingRight: 2
			}));
			const __nsh_hv177 = element("view");
			bindProp(__nsh_hv177, "style", () => ({
				flex: 1,
				overflow: "hidden",
				justifyContent: "center",
				borderRadius: 4,
				backgroundColor: picked() ? theme().accent : theme().surface
			}));
			insert(__nsh_hv177, [() => length >= 8 ? (() => {
				const __nsh_hv178 = element("text");
				bindProp(__nsh_hv178, "style", () => ({
					...text,
					marginHorizontal: theme().gap,
					color: picked() ? theme().onAccent : theme().text,
					fontSize: theme().bodySize,
					fontWeight: "600"
				}));
				insert(__nsh_hv178, () => part.title);
				return __nsh_hv178;
			})() : null, () => length >= 15 && wide && part.time ? (() => {
				const __nsh_hv179 = element("text");
				bindProp(__nsh_hv179, "style", () => ({
					...text,
					marginHorizontal: theme().gap,
					color: picked() ? theme().onAccent : theme().muted,
					fontSize: theme().bodySize
				}));
				insert(__nsh_hv179, () => part.time);
				return __nsh_hv179;
			})() : null]);
			append(__nsh_hv176, __nsh_hv177);
			return __nsh_hv176;
		})();
	};
	return (() => {
		const __nsh_hv180 = element("view");
		prop(__nsh_hv180, "testID", "uhf-airtime-" + index);
		prop(__nsh_hv180, "style", {
			flex: 1,
			minWidth: 0,
			justifyContent: "center"
		});
		insert(__nsh_hv180, () => {
			const item = row();
			if (!item) return null;
			const title = item.state === "title";
			const parts = [];
			const add = (kind, airing) => {
				const part = scale().clip(airing, parts[parts.length - 1]?.part.end);
				if (part) parts.push({
					kind,
					part
				});
			};
			const airings = item.airings;
			if (airings?.length) airings.forEach((airing, i) => add(title && airing.startOffsetMinutes === item.startOffsetMinutes ? "current" : airing.startOffsetMinutes === item.next.startOffsetMinutes ? "next" : "airing-" + i, airing));
			else {
				if (title) add("current", item);
				add("next", item.next);
			}
			const untimed = title && item.startOffsetMinutes === void 0 && item.endOffsetMinutes === void 0 && item.title.trim();
			return [() => parts.map(cell), () => !parts.length ? (() => {
				const __nsh_hv181 = element("text");
				bindProp(__nsh_hv181, "style", () => ({
					...text,
					marginHorizontal: theme().gap,
					fontSize: theme().bodySize,
					color: theme().muted
				}));
				insert(__nsh_hv181, untimed || "Schedule unavailable");
				return __nsh_hv181;
			})() : null];
		});
		return __nsh_hv180;
	})();
}
function rowTarget(row, height) {
	if (!row) return null;
	const listing = gListing(row);
	const next = gJoin([row.next.title, row.next.timeSpan]);
	const label = gJoin([
		row.channel,
		listing.title,
		listing.timeSpan,
		row.playing ? "Playing" : listing.live ? "Live" : "",
		next && "Next " + next
	], ", ");
	return (() => {
		const __nsh_hv182 = element("view");
		prop(__nsh_hv182, "accessible", true);
		bindProp(__nsh_hv182, "role", () => row.select ? "button" : void 0);
		prop(__nsh_hv182, "accessibilityLabel", label || "Unavailable");
		bindProp(__nsh_hv182, "accessibilityState", () => ({ disabled: !row.select }));
		bindProp(__nsh_hv182, "onPress", () => unlessPanned(row.select));
		bindProp(__nsh_hv182, "onContextMenu", () => row.menu);
		bindProp(__nsh_hv182, "onLongPress", () => unlessPanned(row.menu));
		bindProp(__nsh_hv182, "hoverStyle", () => row.select ? { backgroundColor: "#FFFFFF16" } : void 0);
		prop(__nsh_hv182, "style", {
			position: "absolute",
			left: 0,
			right: 0,
			top: 0,
			height
		});
		return __nsh_hv182;
	})();
}
function tileLogo(read) {
	return untracked(() => read().mountedLogo);
}
function liveTile(row, width, height, logo) {
	const playing = computed(() => !!row()?.playing);
	return (() => {
		const __nsh_hv183 = element("view");
		prop(__nsh_hv183, "style", {
			width,
			height,
			flexShrink: 0,
			overflow: "hidden",
			borderRadius: 10,
			alignItems: "center",
			justifyContent: "center",
			backgroundColor: "#272832",
			paddingHorizontal: 4
		});
		const __nsh_hv184 = element("view");
		bindProp(__nsh_hv184, "style", () => ({
			width: width - 8,
			height: Math.max(18, height - 23),
			overflow: "hidden",
			borderRadius: 6,
			pointerEvents: "none"
		}));
		insert(__nsh_hv184, () => logo ? logo(() => {
			const r = row();
			return r && (hostRow.get(r) ?? r);
		}) : row()?.logo?.());
		const __nsh_hv185 = element("text");
		prop(__nsh_hv185, "style", {
			color: gText,
			textAlign: "center",
			fontSize: width < 96 ? 11 : 13,
			fontWeight: "700",
			numberOfLines: 1,
			textOverflow: "ellipsis"
		});
		insert(__nsh_hv185, () => row()?.channel || "");
		append(__nsh_hv183, __nsh_hv184);
		append(__nsh_hv183, __nsh_hv185);
		insert(__nsh_hv183, () => playing() ? (() => {
			const __nsh_hv186 = element("view");
			prop(__nsh_hv186, "style", {
				position: "absolute",
				top: 4,
				right: 4,
				backgroundColor: "#E62C53",
				borderRadius: 8,
				paddingHorizontal: 6,
				paddingVertical: 2
			});
			insert(__nsh_hv186, () => gLine("▶", 10, gText));
			return __nsh_hv186;
		})() : null);
		return __nsh_hv183;
	})();
}
function liveBands(read, wide, theme, drift) {
	const logo = tileLogo(read);
	const assign = recycledKeys();
	let serial = 0;
	const places = computed(() => {
		const frame = read();
		const offer = ++serial;
		const views = assign(frame.rows.map((row) => {
			const key = row.rowKey;
			return !frame.covered && typeof key === "string" && key.trim() ? key : void 0;
		}));
		return frame.rows.map((row, index) => ({
			view: views[index],
			offer,
			index,
			row
		}));
	});
	const native = byTouch();
	const time = computed(() => read().time || "");
	const cursor = computed(() => native ? void 0 : read().time);
	return each(() => places(), (p) => liveRow(p, wide, cursor, time, theme, drift, logo), (p) => p.view);
}
function liveRow(place, wide, cursor, time, theme, drift, logo) {
	const height = rowHeight(wide);
	const width = stationWidth(wide);
	const row = () => place().row;
	const focused = computed(() => !!row()?.focused);
	const hasMenu = computed(() => !!row()?.menu);
	let node = null;
	let laidOut = false;
	const reveal = () => {
		if (focused() && cursor() !== void 0 && laidOut) node?.reveal({
			horizontal: "nearest",
			vertical: "nearest",
			animated: false
		});
	};
	effect(reveal);
	return (() => {
		const __nsh_hv187 = element("view");
		prop(__nsh_hv187, "ref", (v) => {
			node = v;
		});
		prop(__nsh_hv187, "onLayout", () => {
			laidOut = true;
			reveal();
		});
		prop(__nsh_hv187, "style", {
			height,
			flexShrink: 0,
			flexDirection: "row",
			alignItems: "center",
			gap: columnGap
		});
		const __nsh_hv188 = element("view");
		bindProp(__nsh_hv188, "testID", () => "uhf-guide-" + place().index);
		prop(__nsh_hv188, "style", {
			flex: 1,
			minWidth: 0,
			height
		});
		const __nsh_hv189 = element("view");
		prop(__nsh_hv189, "accessibilityElementsHidden", true);
		prop(__nsh_hv189, "style", {
			flex: 1,
			flexDirection: "row",
			alignItems: "center",
			gap: columnGap,
			pointerEvents: "none"
		});
		const __nsh_hv190 = element("view");
		bindProp(__nsh_hv190, "testID", () => focused() ? "uhf-guide-focus" : void 0);
		prop(__nsh_hv190, "style", {
			flex: 1,
			minWidth: 0,
			height,
			overflow: "hidden",
			borderRadius: 10,
			backgroundColor: "#17171E"
		});
		const __nsh_hv191 = element("view");
		bindProp(__nsh_hv191, "style", () => ({
			flex: 1,
			left: drift()
		}));
		insert(__nsh_hv191, () => airCells(row, place().index, time, wide, theme));
		const __nsh_hv192 = element("view");
		bindProp(__nsh_hv192, "style", () => ({
			...mFill,
			borderRadius: 10,
			borderWidth: 2,
			borderColor: focused() ? gText : "transparent"
		}));
		append(__nsh_hv190, __nsh_hv191);
		append(__nsh_hv190, __nsh_hv192);
		append(__nsh_hv189, __nsh_hv190);
		insert(__nsh_hv189, () => liveTile(row, width, height, logo), __nsh_hv190);
		append(__nsh_hv188, __nsh_hv189);
		insert(__nsh_hv188, each(() => [place()], (p) => rowTarget(p().row, height), (p) => p.offer));
		const __nsh_hv193 = element("view");
		prop(__nsh_hv193, "style", { width: menuWidth });
		insert(__nsh_hv193, () => hasMenu() ? (() => {
			const __nsh_hv194 = element("view");
			prop(__nsh_hv194, "style", {
				height: 44,
				borderRadius: 22,
				alignItems: "center",
				justifyContent: "center",
				backgroundColor: gSurface
			});
			const __nsh_hv195 = element("text");
			prop(__nsh_hv195, "accessible", false);
			prop(__nsh_hv195, "style", {
				color: gText,
				fontSize: 15,
				fontWeight: "600"
			});
			const __nsh_hv196 = text("•••");
			append(__nsh_hv195, __nsh_hv196);
			append(__nsh_hv194, __nsh_hv195);
			insert(__nsh_hv194, each(() => [place()], (p) => {
				const { row: item, index } = p();
				return item.menu ? (() => {
					const __nsh_hv197 = element("view");
					prop(__nsh_hv197, "testID", "uhf-guide-" + index + "-menu");
					prop(__nsh_hv197, "accessible", true);
					prop(__nsh_hv197, "role", "button");
					bindProp(__nsh_hv197, "accessibilityLabel", () => "Options for " + item.channel);
					bindProp(__nsh_hv197, "onPress", () => item.menu);
					prop(__nsh_hv197, "hoverStyle", { backgroundColor: "#FFFFFF16" });
					prop(__nsh_hv197, "style", {
						position: "absolute",
						top: 0,
						bottom: 0,
						left: 0,
						right: 0,
						borderRadius: 22
					});
					return __nsh_hv197;
				})() : null;
			}, (p) => p.offer));
			return __nsh_hv194;
		})() : null);
		append(__nsh_hv187, __nsh_hv188);
		append(__nsh_hv187, __nsh_hv193);
		return __nsh_hv187;
	})();
}
function renderSchedule(f, live) {
	const read = live ?? (() => f);
	const wide = windowSize().width - f.columnsWidth >= 740;
	if (!f.columnsOpen && f.emptyMessage && f.allChannels?.run && !f.rows.length) return (() => {
		const __nsh_hv198 = element("view");
		prop(__nsh_hv198, "testID", "uhf-guide");
		prop(__nsh_hv198, "style", {
			flex: 1,
			flexDirection: "row",
			backgroundColor: "#121115"
		});
		const __nsh_hv199 = element("view");
		prop(__nsh_hv199, "style", {
			flex: 1,
			minWidth: 0,
			justifyContent: "center",
			alignItems: "center",
			padding: 20
		});
		const __nsh_hv200 = element("view");
		prop(__nsh_hv200, "style", {
			maxWidth: 590,
			width: "100%",
			gap: 18
		});
		const __nsh_hv201 = element("text");
		prop(__nsh_hv201, "accessible", true);
		prop(__nsh_hv201, "role", "header");
		prop(__nsh_hv201, "style", {
			color: gText,
			fontSize: wide ? 46 : 30,
			fontWeight: "800"
		});
		insert(__nsh_hv201, () => f.groups.label);
		const __nsh_hv202 = element("text");
		prop(__nsh_hv202, "style", {
			color: "#DFDCE1",
			fontSize: wide ? 19 : 16,
			lineHeight: wide ? 28 : 23
		});
		insert(__nsh_hv202, () => f.emptyMessage);
		const __nsh_hv203 = element("view");
		prop(__nsh_hv203, "style", mRow);
		insert(__nsh_hv203, [() => gPill("uhf-schedule-all", f.allChannels.label, f.allChannels.run, { selected: true }), () => gStep("uhf-guide-groups", "Channel groups", f.groups.run)]);
		append(__nsh_hv200, __nsh_hv201);
		append(__nsh_hv200, __nsh_hv202);
		append(__nsh_hv200, __nsh_hv203);
		insert(__nsh_hv200, () => gControl("uhf-guide-empty-action", f.emptyAction, "Open"), __nsh_hv203);
		append(__nsh_hv199, __nsh_hv200);
		insert(__nsh_hv199, () => mPhoto(0, ["linear-gradient(to right,#08060AF5 0%,#161218EB 50%,#140C13B8 100%)"]), __nsh_hv200);
		append(__nsh_hv198, __nsh_hv199);
		insert(__nsh_hv198, () => scheduleNav(read, wide), __nsh_hv199);
		return __nsh_hv198;
	})();
	const slot = readSlot(read);
	const beside = untracked(() => besidePicture(slot()));
	const playing = computed(() => read().preview.playing);
	const theme = timelineTheme(wide);
	const touch = byTouch();
	const track = signal(0);
	const pitch = rowHeight(wide) + rowGap;
	const glide = touch ? createGlide(read, "y", () => pitch, () => track() / (wide ? 3 : 2)) : void 0;
	const drift = () => glide?.drift() ?? 0;
	const input = createGuideInput(read);
	const bands = liveBands(read, wide, theme, drift);
	const lines = f.rows.length ? airLines(() => read().time || "", wide, drift) : null;
	const back = () => {
		const f = read();
		return f.home && (f.pageRoute ?? f.home);
	};
	const canGoBack = computed(() => !!back());
	const notes = [
		() => f.emptyMessage ? (() => {
			const __nsh_hv204 = element("text");
			prop(__nsh_hv204, "style", {
				fontSize: 17,
				color: gText,
				lineHeight: 24
			});
			insert(__nsh_hv204, () => f.emptyMessage);
			return __nsh_hv204;
		})() : null,
		() => !f.rows.length && f.addPlaylist ? gControl("uhf-add-playlist", f.addPlaylist, "Add playlist") : null,
		() => gControl("uhf-guide-empty-action", f.emptyAction, "Open")
	];
	const about = [() => gSummary(read, wide, beside), () => scheduleTools(read, wide)];
	return (() => {
		const __nsh_hv205 = element("view");
		prop(__nsh_hv205, "testID", "uhf-guide");
		prop(__nsh_hv205, "style", {
			flex: 1,
			minHeight: 0
		});
		const __nsh_hv206 = element("view");
		bindProp(__nsh_hv206, "style", () => ({
			minHeight: slotBottom(slot()),
			flexShrink: 0,
			flexDirection: "row"
		}));
		const __nsh_hv207 = element("view");
		bindProp(__nsh_hv207, "style", () => ({ width: slot().x + slot().width }));
		append(__nsh_hv206, __nsh_hv207);
		insert(__nsh_hv206, () => beside ? (() => {
			const __nsh_hv208 = element("view");
			prop(__nsh_hv208, "style", {
				flex: 1,
				minWidth: 0,
				paddingTop: 12,
				paddingHorizontal: wide ? 22 : 10,
				gap: 8
			});
			insert(__nsh_hv208, about);
			return __nsh_hv208;
		})() : null);
		const __nsh_hv210 = element("view");
		prop(__nsh_hv210, "style", {
			flex: 1,
			minHeight: 0,
			flexDirection: "row"
		});
		const __nsh_hv212 = element("view");
		prop(__nsh_hv212, "style", {
			flex: 1,
			minWidth: 0,
			paddingHorizontal: wide ? 22 : 10,
			gap: 8
		});
		insert(__nsh_hv212, [() => f.rows.length ? gHeading(read, wide, theme, drift, (size) => track.set(size)) : null, () => glide && f.rows.length ? (() => {
			const __nsh_hv213 = element("view");
			prop(__nsh_hv213, "testID", "uhf-rows");
			spread(__nsh_hv213, glide.pan);
			spread(__nsh_hv213, panWatch);
			prop(__nsh_hv213, "panActivation", {});
			prop(__nsh_hv213, "onLayout", (e) => glide.measure(e.bounds.size.height));
			prop(__nsh_hv213, "style", {
				flex: 1,
				minHeight: 0,
				overflow: "hidden"
			});
			const __nsh_hv214 = element("view");
			bindProp(__nsh_hv214, "style", () => ({
				gap: rowGap,
				flexShrink: 0,
				top: -glide.along()
			}));
			insert(__nsh_hv214, [bands, lines]);
			append(__nsh_hv213, __nsh_hv214);
			insert(__nsh_hv213, () => glideStopper(glide));
			return __nsh_hv213;
		})() : (() => {
			const __nsh_hv215 = element("scroll");
			prop(__nsh_hv215, "testID", "uhf-rows");
			bindProp(__nsh_hv215, "scrollable", () => input.scrollable());
			prop(__nsh_hv215, "style", {
				flex: 1,
				minHeight: 0
			});
			prop(__nsh_hv215, "contentStyle", {
				gap: rowGap,
				paddingBottom: 14
			});
			const __nsh_hv216 = element("view");
			bindProp(__nsh_hv216, "onWheel", () => input.wheel());
			prop(__nsh_hv216, "style", {
				gap: rowGap,
				flexShrink: 0
			});
			insert(__nsh_hv216, [bands, lines]);
			append(__nsh_hv215, __nsh_hv216);
			insert(__nsh_hv215, notes);
			return __nsh_hv215;
		})()]);
		append(__nsh_hv210, __nsh_hv212);
		insert(__nsh_hv210, [() => f.columnsWidth > 0 ? (() => {
			const __nsh_hv211 = element("view");
			bindProp(__nsh_hv211, "style", () => ({
				width: f.columnsWidth,
				flexShrink: 0,
				pointerEvents: "none"
			}));
			return __nsh_hv211;
		})() : null, () => scheduleNav(read, wide)], __nsh_hv212);
		append(__nsh_hv205, __nsh_hv206);
		append(__nsh_hv205, __nsh_hv210);
		insert(__nsh_hv205, () => aroundPicture(slot, playing, "#101015", "#090910DF"), __nsh_hv206);
		insert(__nsh_hv205, () => beside ? null : (() => {
			const __nsh_hv209 = element("view");
			prop(__nsh_hv209, "style", {
				paddingHorizontal: 10,
				gap: 8,
				flexShrink: 0
			});
			insert(__nsh_hv209, about);
			return __nsh_hv209;
		})(), __nsh_hv210);
		insert(__nsh_hv205, [() => pictureButton(read, slot), () => canGoBack() ? (() => {
			const __nsh_hv217 = element("view");
			prop(__nsh_hv217, "style", {
				position: "absolute",
				left: backLeft,
				top: backTop,
				width: backSize,
				height: backSize,
				borderRadius: backSize / 2,
				backgroundColor: "#19191CE0",
				alignItems: "center",
				justifyContent: "center"
			});
			const __nsh_hv218 = element("text");
			prop(__nsh_hv218, "accessibilityElementsHidden", true);
			prop(__nsh_hv218, "style", {
				color: gText,
				fontSize: 30,
				lineHeight: 34,
				fontWeight: "600"
			});
			const __nsh_hv219 = text("‹");
			append(__nsh_hv218, __nsh_hv219);
			append(__nsh_hv217, __nsh_hv218);
			insert(__nsh_hv217, () => offerHit("uhf-home-open", back, () => "Back", backSize / 2));
			return __nsh_hv217;
		})() : null]);
		return __nsh_hv205;
	})();
}
const tvEdge = 48;
const tvTop = 27;
const tvRight = 912;
const tvRailWidth = 100;
const tvInk = "#141216";
const tvRed = "#FF4D5E";
const tvOneLine = {
	numberOfLines: 1,
	textOverflow: "ellipsis"
};
function tvText(text, size, color, more = {}) {
	return (() => {
		const __nsh_hv220 = element("text");
		bindProp(__nsh_hv220, "style", () => ({
			fontSize: size,
			lineHeight: Math.round(size * 1.35),
			...tvOneLine,
			...more,
			color: typeof color === "function" ? color() : color
		}));
		insert(__nsh_hv220, () => text());
		return __nsh_hv220;
	})();
}
/** How far the programme on now has run (0 to 1), and the minutes it has left. */
function airProgress(row) {
	const start = row?.startOffsetMinutes, end = row?.endOffsetMinutes;
	if (!row?.live || start === void 0 || end === void 0 || !(start <= 0 && end > 0)) return;
	return {
		done: -start / (end - start),
		left: Math.ceil(end)
	};
}
function tvBar(done, width) {
	return (() => {
		const __nsh_hv221 = element("view");
		prop(__nsh_hv221, "style", {
			width,
			height: 4,
			borderRadius: 2,
			overflow: "hidden",
			backgroundColor: "#FFFFFF33"
		});
		const __nsh_hv222 = element("view");
		bindProp(__nsh_hv222, "style", () => ({
			width: `${Math.round(100 * done())}%`,
			height: 4,
			backgroundColor: tvRed
		}));
		append(__nsh_hv221, __nsh_hv222);
		return __nsh_hv221;
	})();
}
function tvFacts(row, facts, size, width) {
	const listing = computed(() => gListing(row()));
	const progress = computed(() => airProgress(row()));
	const title = computed(() => row()?.state === "unavailable" ? "Unavailable" : listing().title || "No information");
	return (() => {
		const __nsh_hv223 = element("view");
		prop(__nsh_hv223, "style", { width });
		const __nsh_hv224 = element("text");
		prop(__nsh_hv224, "accessible", true);
		prop(__nsh_hv224, "role", "header");
		prop(__nsh_hv224, "testID", "uhf-tv-title");
		bindProp(__nsh_hv224, "style", () => ({
			color: gText,
			fontSize: size,
			lineHeight: Math.round(size * 1.25),
			fontWeight: "800",
			...tvOneLine
		}));
		insert(__nsh_hv224, () => title());
		const __nsh_hv225 = element("view");
		prop(__nsh_hv225, "style", {
			height: 24,
			flexDirection: "row",
			alignItems: "center",
			gap: 14
		});
		insert(__nsh_hv225, [
			() => listing().timeSpan ? tvText(() => listing().timeSpan, 16, gText) : null,
			() => progress() ? tvBar(() => progress()?.done ?? 0, 130) : null,
			() => progress() ? tvText(() => (progress()?.left ?? 0) + " min left", 16, gMuted) : null
		]);
		const __nsh_hv226 = element("text");
		prop(__nsh_hv226, "style", {
			color: "#E6E2E2",
			fontSize: 16,
			lineHeight: 22,
			height: 44,
			numberOfLines: 2,
			textOverflow: "ellipsis"
		});
		insert(__nsh_hv226, () => listing().title && facts().description || " ");
		append(__nsh_hv223, __nsh_hv224);
		append(__nsh_hv223, __nsh_hv225);
		append(__nsh_hv223, __nsh_hv226);
		insert(__nsh_hv223, () => tvText(() => row()?.channel || facts().group, 16, "#D2D3DC", { fontWeight: "500" }), __nsh_hv224);
		insert(__nsh_hv223, () => facts().next ? tvText(() => facts().next, 14, gMuted, { marginTop: 4 }) : null);
		return __nsh_hv223;
	})();
}
/** Whether the menu has the focus. */
const tvMenu = (f) => !!(f.destinationFocus || f.listFocus || f.addPlaylist?.focused);
/** The menu in the order Patina moves through it. */
function tvEntries(f) {
	const entries = (f.navigation ?? []).map((item, n) => ({
		id: "uhf-tv-nav-" + n,
		label: item.label,
		icon: item.icon,
		focused: f.destinationFocus === n + 1,
		selected: !!f.timeline && item.selected,
		bottom: !!item.bottom,
		run: item.selected ? f.timeline ? f.now.run : f.switchPage : item.run
	}));
	if (f.timeline || !entries.length) return entries;
	const list = f.favorites?.run ? f.favorites : f.allChannels?.run ? f.allChannels : void 0;
	if (list) entries.splice(1, 0, {
		id: "uhf-tv-list",
		label: list.label,
		glyph: f.favorites?.run ? "♥" : "☷",
		focused: !!f.listFocus,
		selected: false,
		bottom: false,
		run: list.run
	});
	if (f.addPlaylist) entries.push({
		id: "uhf-tv-add",
		label: f.addPlaylist.label || "Add playlist",
		glyph: "＋",
		focused: !!f.addPlaylist.focused,
		selected: false,
		bottom: true,
		run: f.addPlaylist.run
	});
	return entries;
}
function tvRail(read) {
	const entries = computed(() => tvEntries(read()));
	const shape = computed(() => entries().map((entry) => entry.id + (entry.bottom ? "." : "")).join());
	const open = computed(() => entries().some((entry) => entry.focused));
	const item = (n, height) => {
		const entry = () => entries()[n];
		const focused = computed(() => !!entry()?.focused);
		const color = () => focused() ? gInk : gText;
		return (() => {
			const __nsh_hv227 = element("view");
			bindProp(__nsh_hv227, "testID", () => focused() ? "uhf-tv-rail-focus" : void 0);
			prop(__nsh_hv227, "style", {
				height,
				justifyContent: "center"
			});
			const __nsh_hv228 = element("view");
			bindProp(__nsh_hv228, "style", () => ({
				height: Math.min(44, height),
				width: open() ? 216 : 44,
				borderRadius: 22,
				flexDirection: "row",
				alignItems: "center",
				gap: 14,
				paddingHorizontal: 12,
				overflow: "hidden",
				backgroundColor: focused() ? gText : entry()?.selected ? "#FFFFFF33" : "transparent"
			}));
			const __nsh_hv229 = element("view");
			prop(__nsh_hv229, "style", {
				width: 20,
				height: 24,
				flexShrink: 0,
				alignItems: "center",
				justifyContent: "center"
			});
			insert(__nsh_hv229, () => entry()?.icon ? (() => {
				const __nsh_hv230 = element("image");
				bindProp(__nsh_hv230, "src", () => entry().icon);
				bindProp(__nsh_hv230, "style", () => ({
					width: 20,
					height: 20,
					tintColor: color()
				}));
				return __nsh_hv230;
			})() : (() => {
				const __nsh_hv231 = element("text");
				bindProp(__nsh_hv231, "style", () => ({
					fontSize: 18,
					lineHeight: 24,
					color: color()
				}));
				insert(__nsh_hv231, () => entry()?.glyph ?? "");
				return __nsh_hv231;
			})());
			append(__nsh_hv228, __nsh_hv229);
			insert(__nsh_hv228, () => open() ? (() => {
				const __nsh_hv232 = element("text");
				bindProp(__nsh_hv232, "style", () => ({
					flex: 1,
					minWidth: 0,
					fontSize: 16,
					lineHeight: 22,
					fontWeight: focused() ? "700" : "400",
					color: color(),
					...tvOneLine
				}));
				insert(__nsh_hv232, () => entry()?.label ?? "");
				return __nsh_hv232;
			})() : null);
			append(__nsh_hv227, __nsh_hv228);
			insert(__nsh_hv227, () => offerHit(entry()?.id ?? "uhf-tv-nav", () => entry()?.run, () => entry()?.label ?? "", 22, () => ({
				disabled: !entry()?.run,
				selected: !!entry()?.selected
			}), "tab"));
			return __nsh_hv227;
		})();
	};
	return [() => open() ? (() => {
		const __nsh_hv233 = element("view");
		prop(__nsh_hv233, "style", {
			...mFill,
			pointerEvents: "none",
			backgroundColor: "#000000A6"
		});
		return __nsh_hv233;
	})() : null, () => {
		const all = shape() ? shape().split(",") : [];
		if (!all.length) return null;
		const height = Math.min(48, Math.floor(486 / all.length));
		const some = (bottom) => all.map((id, n) => id.endsWith(".") === bottom ? item(n, height) : null);
		return (() => {
			const __nsh_hv234 = element("view");
			prop(__nsh_hv234, "testID", "uhf-tv-rail");
			bindProp(__nsh_hv234, "style", () => ({
				position: "absolute",
				left: 0,
				top: 0,
				bottom: 0,
				width: open() ? 280 : tvRailWidth,
				paddingLeft: tvEdge,
				paddingTop: tvTop,
				paddingBottom: 27,
				backgroundColor: open() ? "#121015" : "#09090D"
			}));
			const __nsh_hv235 = element("view");
			prop(__nsh_hv235, "style", { flex: 1 });
			append(__nsh_hv234, __nsh_hv235);
			insert(__nsh_hv234, () => some(false), __nsh_hv235);
			insert(__nsh_hv234, () => some(true));
			return __nsh_hv234;
		})();
	}];
}
const tvGuideLeft = 108;
const tvStation = 172;
const tvGridLeft = 284;
const tvGridWidth = 628;
const tvRowsTop = 218;
const tvPitch = 46;
const tvRowHeight = 42;
const tvRowsShown = 6;
/** The first row drawn: the focus rests on the third, except near the ends. */
function tvLead(rows, shown = tvRowsShown, before = 2) {
	const at = Math.max(0, rows.findIndex((row) => row.focused));
	return Math.max(0, Math.min(at - before, rows.length - shown));
}
/** What one row draws: programmes, and "No info" where the guide has none. */
function tvCells(row, time) {
	if (!row || row.state === "unavailable") return [];
	const scale = airScale(time, true), span = 90, lead = scale.lead;
	const titled = row.state === "title";
	const sent = row.airings;
	const airings = sent?.length ? sent : titled ? [row, row.next] : [row.next];
	const cells = [];
	const gap = (start, end) => {
		if (end - start < 1) return;
		cells.push({
			start,
			end,
			title: "No info",
			gap: true,
			early: false,
			focused: row.focused && !titled && start <= lead && lead < end
		});
	};
	let at = 0;
	for (const airing of airings) {
		const part = scale.clip(airing, at);
		if (!part) continue;
		gap(at, part.start);
		cells.push({
			start: part.start,
			end: part.end,
			title: part.title,
			gap: false,
			early: (airing.startOffsetMinutes ?? 0) + lead < 0,
			focused: row.focused && titled && airing.startOffsetMinutes === row.startOffsetMinutes
		});
		at = part.end;
	}
	gap(at, span);
	return cells;
}
/** The place of a cell. A focused programme too short to read grows. */
function tvCellBox(cell) {
	const at = (minutes) => minutes * tvGridWidth / 90;
	const natural = at(cell.end - cell.start) - 3;
	const width = cell.focused ? Math.max(natural, 150) : natural;
	return {
		left: Math.min(at(cell.start), tvGridWidth - width),
		width,
		natural
	};
}
function tvCell(cell, tone, resting) {
	const { left, width } = tvCellBox(cell);
	const lit = cell.focused && !resting;
	return (() => {
		const __nsh_hv236 = element("view");
		prop(__nsh_hv236, "testID", lit ? "uhf-tv-focus" : void 0);
		bindProp(__nsh_hv236, "style", () => ({
			position: "absolute",
			top: 0,
			height: tvRowHeight,
			left,
			width,
			borderRadius: 8,
			overflow: "hidden",
			justifyContent: "center",
			paddingHorizontal: width < 44 ? 4 : 10,
			backgroundColor: lit ? gText : cell.focused ? "#5A5560" : cell.gap ? "#17161B" : tone
		}));
		const __nsh_hv237 = element("text");
		bindProp(__nsh_hv237, "style", () => ({
			fontSize: cell.gap ? 14 : 16,
			lineHeight: 22,
			fontWeight: lit ? "700" : "400",
			color: lit ? gInk : cell.gap ? gMuted : gText,
			...tvOneLine
		}));
		insert(__nsh_hv237, () => width < 44 ? "·" : (cell.early ? "◂ " : "") + cell.title);
		append(__nsh_hv236, __nsh_hv237);
		return __nsh_hv236;
	})();
}
function tvRow(place, time, named, menu, logo) {
	const row = () => place().row;
	const focused = computed(() => !!row()?.focused);
	const onName = computed(() => focused() && named());
	const playing = computed(() => !!row()?.playing);
	const channel = computed(() => row()?.channel ?? "");
	const tone = computed(() => tones[gHash(channel()) % tones.length]);
	const cells = computed(() => JSON.stringify(tvCells(row(), time())));
	return (() => {
		const __nsh_hv238 = element("view");
		prop(__nsh_hv238, "style", {
			height: tvRowHeight,
			marginBottom: 4,
			flexDirection: "row"
		});
		const __nsh_hv239 = element("view");
		bindProp(__nsh_hv239, "testID", () => onName() ? "uhf-tv-name-focus" : void 0);
		bindProp(__nsh_hv239, "style", () => ({
			width: tvStation,
			height: tvRowHeight,
			marginRight: 4,
			borderRadius: 8,
			paddingHorizontal: 6,
			gap: 8,
			flexDirection: "row",
			alignItems: "center",
			backgroundColor: onName() ? gText : focused() ? "#3A3640" : "#17161B"
		}));
		const __nsh_hv240 = element("view");
		bindProp(__nsh_hv240, "style", () => ({
			width: 34,
			height: 30,
			flexShrink: 0,
			borderRadius: 6,
			overflow: "hidden",
			pointerEvents: "none",
			backgroundColor: tone()
		}));
		insert(__nsh_hv240, () => logo ? logo(row) : row()?.logo?.());
		const __nsh_hv241 = element("text");
		bindProp(__nsh_hv241, "style", () => ({
			flex: 1,
			minWidth: 0,
			fontSize: 14,
			lineHeight: 17,
			numberOfLines: 2,
			textOverflow: "ellipsis",
			fontWeight: focused() || playing() ? "700" : "400",
			color: onName() ? gInk : playing() ? tvRed : gText
		}));
		insert(__nsh_hv241, () => (playing() ? "▶ " : "") + (channel() || "Unavailable"));
		append(__nsh_hv239, __nsh_hv240);
		append(__nsh_hv239, __nsh_hv241);
		const __nsh_hv242 = element("view");
		prop(__nsh_hv242, "style", {
			width: tvGridWidth,
			height: tvRowHeight
		});
		insert(__nsh_hv242, () => {
			const all = JSON.parse(cells());
			return [...all.filter((c) => !c.focused), ...all.filter((c) => c.focused)].map((c) => tvCell(c, tone() + "B0", named() || menu()));
		});
		append(__nsh_hv238, __nsh_hv239);
		append(__nsh_hv238, __nsh_hv242);
		insert(__nsh_hv238, each(() => [place()], (p) => rowTarget(p().row, tvRowHeight), (p) => p.offer));
		return __nsh_hv238;
	})();
}
/** What OK and Left do from here, in the viewer's words. */
function tvHint(f) {
	const row = f.rows.find((r) => r.focused);
	if (onChannelName(f)) return "OK channel options   ·   ◀ groups   ·   ▶ programmes";
	return (row?.live || row?.state !== "title" ? row?.playing ? "OK full screen" : "OK play here, again for full screen" : "OK details") + "   ·   ◀ earlier, then options and groups";
}
function tvGuide(read) {
	const slot = readSlot(read);
	const playing = computed(() => read().preview.playing);
	const pictured = computed(() => read().preview.focused);
	const time = computed(() => read().time || "");
	const scale = computed(() => airScale(time(), true));
	const current = computed(() => read().rows.find((row) => row.focused));
	const live = computed(() => !!airProgress(current()));
	const menu = computed(() => tvMenu(read()) || pictured());
	const named = computed(() => onChannelName(read()) && !menu());
	const lead = computed(() => tvLead(read().rows));
	const logo = tileLogo(read);
	const assign = recycledKeys();
	let serial = 0;
	const places = computed(() => {
		const f = read(), offer = ++serial;
		const views = assign(f.rows.map((row) => !f.covered && row.rowKey?.trim() ? row.rowKey : void 0));
		return f.rows.map((row, index) => ({
			view: views[index],
			offer,
			index,
			row
		}));
	});
	const beside = () => slot().x + slot().width + 20;
	const at = (minutes) => minutes * tvGridWidth / 90;
	return (() => {
		const __nsh_hv243 = element("view");
		prop(__nsh_hv243, "testID", "uhf-guide");
		prop(__nsh_hv243, "style", {
			flex: 1,
			minHeight: 0
		});
		const __nsh_hv244 = element("view");
		prop(__nsh_hv244, "testID", "uhf-picture");
		bindProp(__nsh_hv244, "style", () => ({
			position: "absolute",
			left: slot().x,
			top: slot().y,
			width: slot().width,
			height: slot().height,
			alignItems: "center",
			justifyContent: "center",
			backgroundColor: playing() ? "transparent" : "#1D1D26",
			borderWidth: pictured() ? 4 : 0,
			borderColor: gText
		}));
		insert(__nsh_hv244, [() => playing() ? null : tvText(() => "Nothing playing", 16, gMuted), () => pictured() ? (() => {
			const __nsh_hv245 = element("view");
			prop(__nsh_hv245, "style", {
				backgroundColor: gText,
				borderRadius: 18,
				paddingHorizontal: 16,
				paddingVertical: 7
			});
			insert(__nsh_hv245, () => tvText(() => "OK full screen", 16, gInk, { fontWeight: "700" }));
			return __nsh_hv245;
		})() : null]);
		const __nsh_hv246 = element("view");
		bindProp(__nsh_hv246, "style", () => ({
			position: "absolute",
			left: beside(),
			top: slot().y
		}));
		insert(__nsh_hv246, [() => tvFacts(current, () => ({
			group: read().groups.label,
			description: read().description,
			next: ""
		}), 28, tvRight - beside()), () => tvText(() => tvHint(read()), 14, gMuted, { marginTop: 6 })]);
		const __nsh_hv247 = element("view");
		prop(__nsh_hv247, "style", {
			position: "absolute",
			left: tvGuideLeft,
			top: 190,
			width: tvStation,
			height: 24,
			justifyContent: "center"
		});
		insert(__nsh_hv247, () => tvText(() => "◀ " + (read().groups.label || "Channels"), 16, gText, { fontWeight: "700" }));
		const __nsh_hv248 = element("view");
		prop(__nsh_hv248, "testID", "uhf-ruler");
		prop(__nsh_hv248, "style", {
			position: "absolute",
			left: tvGridLeft,
			top: 190,
			width: tvGridWidth,
			height: 24
		});
		insert(__nsh_hv248, () => scale().halves.map((offset) => (() => {
			const __nsh_hv249 = element("view");
			bindProp(__nsh_hv249, "style", () => ({
				position: "absolute",
				left: at(offset) + 4,
				top: 1,
				width: at(30) - 8
			}));
			insert(__nsh_hv249, () => tvText(() => scale().label(offset), 14, gMuted, { fontWeight: "600" }));
			return __nsh_hv249;
		})()));
		const __nsh_hv250 = element("view");
		prop(__nsh_hv250, "testID", "uhf-rows");
		prop(__nsh_hv250, "style", {
			position: "absolute",
			left: tvGuideLeft,
			top: tvRowsTop,
			right: 0,
			bottom: 0,
			overflow: "hidden"
		});
		const __nsh_hv251 = element("view");
		bindProp(__nsh_hv251, "style", () => ({
			position: "absolute",
			left: 0,
			top: -lead() * tvPitch,
			width: 804
		}));
		insert(__nsh_hv251, each(() => places(), (p) => tvRow(p, time, named, menu, logo), (p) => p.view));
		const __nsh_hv253 = element("view");
		prop(__nsh_hv253, "style", {
			position: "absolute",
			left: 0,
			right: 0,
			bottom: 0,
			height: 46,
			pointerEvents: "none",
			backgroundImage: "linear-gradient(to bottom, #06050866 0%, #060508F2 100%)"
		});
		append(__nsh_hv250, __nsh_hv251);
		append(__nsh_hv250, __nsh_hv253);
		insert(__nsh_hv250, () => live() ? (() => {
			const __nsh_hv252 = element("view");
			prop(__nsh_hv252, "testID", "uhf-now-line");
			bindProp(__nsh_hv252, "style", () => ({
				position: "absolute",
				top: 0,
				bottom: 0,
				width: 2,
				pointerEvents: "none",
				left: 176 + at(scale().lead),
				backgroundColor: tvRed
			}));
			return __nsh_hv252;
		})() : null, __nsh_hv253);
		append(__nsh_hv243, __nsh_hv244);
		append(__nsh_hv243, __nsh_hv246);
		append(__nsh_hv243, __nsh_hv247);
		append(__nsh_hv243, __nsh_hv248);
		append(__nsh_hv243, __nsh_hv250);
		insert(__nsh_hv243, () => aroundPicture(slot, playing, "#060508", "#090910DF"), __nsh_hv244);
		insert(__nsh_hv243, () => tvRail(read));
		return __nsh_hv243;
	})();
}
/** An empty list says why, and shows the one thing OK does. */
function tvEmpty(read) {
	const out = computed(() => read().emptyAction.run ? read().emptyAction : void 0);
	const others = computed(() => !!read().allChannels?.run);
	return (() => {
		const __nsh_hv254 = element("view");
		prop(__nsh_hv254, "testID", "uhf-guide");
		prop(__nsh_hv254, "style", {
			flex: 1,
			minHeight: 0,
			backgroundColor: tvInk
		});
		const __nsh_hv255 = element("view");
		prop(__nsh_hv255, "style", {
			...mFill,
			left: 128,
			right: tvEdge,
			justifyContent: "center",
			gap: 16
		});
		const __nsh_hv256 = element("text");
		prop(__nsh_hv256, "accessible", true);
		prop(__nsh_hv256, "role", "header");
		prop(__nsh_hv256, "style", {
			color: gText,
			fontSize: 40,
			lineHeight: 50,
			fontWeight: "800",
			...tvOneLine
		});
		insert(__nsh_hv256, () => read().groups.label || "Live TV");
		const __nsh_hv257 = element("text");
		prop(__nsh_hv257, "style", {
			color: "#E6E2E2",
			fontSize: 18,
			lineHeight: 28,
			maxWidth: 580
		});
		insert(__nsh_hv257, () => read().emptyMessage || (read().state === "loading" ? "Loading channels…" : "There are no channels in this list."));
		append(__nsh_hv255, __nsh_hv256);
		append(__nsh_hv255, __nsh_hv257);
		insert(__nsh_hv255, [() => out() ? (() => {
			const __nsh_hv258 = element("view");
			prop(__nsh_hv258, "testID", "uhf-tv-empty-action");
			prop(__nsh_hv258, "accessible", true);
			prop(__nsh_hv258, "role", "button");
			bindProp(__nsh_hv258, "onPress", () => out()?.run);
			prop(__nsh_hv258, "style", {
				alignSelf: "flex-start",
				height: 48,
				borderRadius: 24,
				paddingHorizontal: 22,
				justifyContent: "center",
				backgroundColor: gText
			});
			insert(__nsh_hv258, () => tvText(() => out()?.label || "Open", 18, gInk, { fontWeight: "700" }));
			return __nsh_hv258;
		})() : null, () => tvText(() => others() ? "◀ groups   ·   Back shows all channels" : "◀ groups and sections", 14, gMuted)]);
		append(__nsh_hv254, __nsh_hv255);
		insert(__nsh_hv254, () => tvRail(read));
		return __nsh_hv254;
	})();
}
const tvHomeLeft = 116;
const tvCard = 188;
const tvCardPitch = 202;
const tvCardHeight = 168;
const tvShelfTop = 296;
function tvHomeCard(place, lit, logo) {
	const row = () => place().row;
	const focused = computed(() => !!row()?.focused);
	const white = computed(() => focused() && lit());
	const listing = computed(() => gListing(row()));
	const channel = computed(() => row()?.channel ?? "");
	const progress = computed(() => airProgress(row()));
	return (() => {
		const __nsh_hv259 = element("view");
		bindProp(__nsh_hv259, "testID", () => white() ? "uhf-tv-focus" : void 0);
		bindProp(__nsh_hv259, "style", () => ({
			width: tvCard,
			height: tvCardHeight,
			marginRight: 14,
			borderRadius: 14,
			overflow: "hidden",
			borderWidth: 3,
			borderColor: white() ? gText : focused() ? "#FFFFFF66" : "transparent",
			backgroundColor: white() ? gText : "#222127"
		}));
		const __nsh_hv260 = element("view");
		bindProp(__nsh_hv260, "style", () => ({
			height: 92,
			alignItems: "center",
			justifyContent: "center",
			backgroundColor: tones[gHash(channel()) % tones.length]
		}));
		const __nsh_hv261 = element("view");
		prop(__nsh_hv261, "style", {
			width: 120,
			height: 64,
			pointerEvents: "none"
		});
		insert(__nsh_hv261, () => logo ? logo(row) : row()?.logo?.());
		const __nsh_hv263 = element("view");
		prop(__nsh_hv263, "style", {
			position: "absolute",
			left: 0,
			right: 0,
			bottom: 0
		});
		insert(__nsh_hv263, () => progress() ? tvBar(() => progress()?.done ?? 0, "100%") : null);
		append(__nsh_hv260, __nsh_hv261);
		append(__nsh_hv260, __nsh_hv263);
		insert(__nsh_hv260, () => row()?.playing ? (() => {
			const __nsh_hv262 = element("view");
			prop(__nsh_hv262, "style", {
				position: "absolute",
				left: 8,
				top: 8,
				height: 24,
				borderRadius: 12,
				paddingHorizontal: 10,
				justifyContent: "center",
				backgroundColor: "#000000BB"
			});
			insert(__nsh_hv262, () => tvText(() => "▶ Playing", 14, gText, { fontWeight: "700" }));
			return __nsh_hv262;
		})() : null, __nsh_hv263);
		const __nsh_hv264 = element("view");
		prop(__nsh_hv264, "style", {
			paddingHorizontal: 10,
			paddingTop: 6
		});
		const __nsh_hv265 = element("text");
		bindProp(__nsh_hv265, "style", () => ({
			fontSize: 14,
			lineHeight: 18,
			numberOfLines: 2,
			textOverflow: "ellipsis",
			color: white() ? "#464446" : gMuted
		}));
		insert(__nsh_hv265, () => listing().title ? channel() : "No information");
		append(__nsh_hv264, __nsh_hv265);
		insert(__nsh_hv264, () => tvText(() => listing().title || channel() || "Unavailable", 16, () => white() ? gInk : gText, { fontWeight: "700" }), __nsh_hv265);
		append(__nsh_hv259, __nsh_hv260);
		append(__nsh_hv259, __nsh_hv264);
		insert(__nsh_hv259, each(() => [place()], (p) => rowTarget(p().row, tvCardHeight), (p) => p.offer));
		return __nsh_hv259;
	})();
}
function tvHome(read) {
	const current = computed(() => read().rows.find((row) => row.focused));
	const menu = computed(() => tvMenu(read()));
	const named = computed(() => onChannelName(read()) && !menu());
	const lead = computed(() => tvLead(read().rows, 4, 1));
	const place = computed(() => Math.max(0, read().rows.findIndex((row) => row.focused)) - lead());
	const logo = tileLogo(read);
	const assign = recycledKeys();
	let serial = 0;
	const places = computed(() => {
		const f = read(), offer = ++serial;
		const views = assign(f.rows.map((row) => !f.covered && row.rowKey?.trim() ? row.rowKey : void 0));
		return f.rows.map((row, index) => ({
			view: views[index],
			offer,
			index,
			row
		}));
	});
	const next = () => {
		const after = current()?.next;
		return after?.title ? gJoin(["Next " + after.timeSpan, after.title]) : "";
	};
	return (() => {
		const __nsh_hv266 = element("view");
		prop(__nsh_hv266, "testID", "uhf-guide");
		prop(__nsh_hv266, "style", {
			flex: 1,
			minHeight: 0
		});
		const __nsh_hv267 = element("view");
		prop(__nsh_hv267, "style", {
			...mFill,
			pointerEvents: "none",
			backgroundImage: "linear-gradient(to right, #1B0B0D 0%, #0D0A10 50%, #0F2523 100%)"
		});
		const __nsh_hv268 = element("view");
		prop(__nsh_hv268, "style", {
			position: "absolute",
			left: tvHomeLeft,
			top: 39
		});
		insert(__nsh_hv268, () => tvFacts(current, () => ({
			group: read().groups.label,
			description: read().description,
			next: next()
		}), 40, 640));
		const __nsh_hv269 = element("view");
		prop(__nsh_hv269, "style", {
			position: "absolute",
			left: tvHomeLeft,
			top: 264,
			width: 796
		});
		insert(__nsh_hv269, () => tvText(() => "On now  ·  " + (read().groups.label || "Channels"), 18, "#D6D1D1", { fontWeight: "700" }));
		const __nsh_hv270 = element("view");
		prop(__nsh_hv270, "testID", "uhf-shelf");
		prop(__nsh_hv270, "style", {
			position: "absolute",
			left: tvHomeLeft,
			right: 0,
			top: tvShelfTop,
			height: tvCardHeight,
			overflow: "hidden"
		});
		const __nsh_hv271 = element("view");
		bindProp(__nsh_hv271, "style", () => ({
			position: "absolute",
			left: -lead() * tvCardPitch,
			top: 0,
			flexDirection: "row"
		}));
		insert(__nsh_hv271, each(() => places(), (p) => tvHomeCard(p, () => !menu() && !named(), logo), (p) => p.view));
		append(__nsh_hv270, __nsh_hv271);
		const __nsh_hv272 = element("view");
		bindProp(__nsh_hv272, "testID", () => named() ? "uhf-tv-name-focus" : void 0);
		bindProp(__nsh_hv272, "style", () => ({
			position: "absolute",
			left: tvHomeLeft + place() * tvCardPitch,
			top: 470,
			height: 40,
			width: tvCard,
			borderRadius: 20,
			alignItems: "center",
			justifyContent: "center",
			backgroundColor: named() ? gText : "#FFFFFF1A"
		}));
		insert(__nsh_hv272, [() => tvText(() => (named() ? "" : "▼ ") + "Channel options", 15, () => named() ? gInk : gText, { fontWeight: "600" }), () => offerHit("uhf-tv-options", () => current()?.menu, () => "Channel options", 20)]);
		append(__nsh_hv266, __nsh_hv267);
		append(__nsh_hv266, __nsh_hv268);
		append(__nsh_hv266, __nsh_hv269);
		append(__nsh_hv266, __nsh_hv270);
		append(__nsh_hv266, __nsh_hv272);
		insert(__nsh_hv266, () => tvRail(read));
		return __nsh_hv266;
	})();
}
function tvPill(id, control, more = {}) {
	if (!control?.label) return null;
	const ink = control.focused ? control.destructive ? "#9E1B12" : gInk : control.destructive ? "#FF9C93" : control.run ? gText : gMuted;
	return (() => {
		const __nsh_hv273 = element("view");
		bindProp(__nsh_hv273, "testID", () => control.focused ? "uhf-tv-focus" : void 0);
		bindProp(__nsh_hv273, "style", () => ({
			height: more.tall ? 48 : 40,
			width: more.width,
			maxWidth: 260,
			borderRadius: 24,
			flexShrink: 0,
			paddingHorizontal: 18,
			justifyContent: "center",
			backgroundColor: control.focused ? gText : control.selected ? "#FFFFFF40" : "#FFFFFF1A"
		}));
		const __nsh_hv274 = element("view");
		prop(__nsh_hv274, "testID", id);
		prop(__nsh_hv274, "accessible", true);
		prop(__nsh_hv274, "role", "button");
		bindProp(__nsh_hv274, "accessibilityLabel", () => control.label);
		bindProp(__nsh_hv274, "accessibilityState", () => ({
			disabled: !control.run,
			selected: control.selected
		}));
		bindProp(__nsh_hv274, "onPress", () => control.run);
		prop(__nsh_hv274, "style", {
			...mFill,
			borderRadius: 24
		});
		append(__nsh_hv273, __nsh_hv274);
		insert(__nsh_hv273, () => tvText(() => (more.before ?? "") + control.label, 16, ink, { fontWeight: control.focused || control.selected ? "700" : "500" }), __nsh_hv274);
		return __nsh_hv273;
	})();
}
const tvTileHeight = (width) => Math.round((width - 6) / 2.1) + 56;
function tvTile(id, card, run, art, width) {
	const value = mPercent(card.completed, card.positionSecs, card.durationSecs);
	return (() => {
		const __nsh_hv275 = element("view");
		bindProp(__nsh_hv275, "testID", () => card.focused ? "uhf-tv-focus" : void 0);
		bindProp(__nsh_hv275, "style", () => ({
			width,
			height: tvTileHeight(width),
			borderRadius: 14,
			overflow: "hidden",
			borderWidth: 3,
			flexShrink: 0,
			borderColor: card.focused ? gText : card.selected ? "#FFFFFF66" : "transparent",
			backgroundColor: card.focused ? gText : "#222127"
		}));
		const __nsh_hv276 = element("text");
		bindProp(__nsh_hv276, "style", () => ({
			fontSize: 15,
			lineHeight: 19,
			paddingHorizontal: 10,
			paddingTop: 5,
			numberOfLines: 2,
			textOverflow: "ellipsis",
			fontWeight: "600",
			color: card.focused ? gInk : gText
		}));
		insert(__nsh_hv276, () => card.label);
		const __nsh_hv277 = element("view");
		prop(__nsh_hv277, "testID", id);
		prop(__nsh_hv277, "accessible", true);
		prop(__nsh_hv277, "role", run ? "button" : void 0);
		bindProp(__nsh_hv277, "accessibilityLabel", () => gJoin([card.label, mWatched(value)], ", "));
		prop(__nsh_hv277, "onPress", run);
		prop(__nsh_hv277, "style", mFill);
		append(__nsh_hv275, __nsh_hv276);
		append(__nsh_hv275, __nsh_hv277);
		insert(__nsh_hv275, () => mCardArt(art, value), __nsh_hv276);
		return __nsh_hv275;
	})();
}
const tvPageTitle = (text) => (() => {
	const __nsh_hv278 = element("text");
	prop(__nsh_hv278, "accessible", true);
	prop(__nsh_hv278, "role", "header");
	prop(__nsh_hv278, "style", {
		color: gText,
		fontSize: 28,
		lineHeight: 36,
		fontWeight: "800",
		...tvOneLine
	});
	insert(__nsh_hv278, text);
	return __nsh_hv278;
})();
function tvBrowse(f) {
	const id = "uhf-" + f.kind, side = 196, left = 260, gap = 12;
	const columns = Math.max(1, Math.floor(f.columns) || 1);
	const width = Math.floor((652 - (columns - 1) * gap) / columns);
	const tall = tvTileHeight(width);
	const rows = Array.from({ length: Math.ceil(f.cards.length / columns) }, (_, row) => {
		const cards = f.cards.slice(row * columns, (row + 1) * columns);
		return {
			row,
			cards,
			focused: cards.some((card) => card.focused)
		};
	});
	const lead = tvLead(rows, 2, 0);
	const picking = f.category.focused || f.source.focused;
	return (() => {
		const __nsh_hv279 = element("view");
		prop(__nsh_hv279, "testID", id);
		prop(__nsh_hv279, "style", {
			flex: 1,
			minHeight: 0,
			backgroundColor: tvInk
		});
		const __nsh_hv280 = element("view");
		prop(__nsh_hv280, "style", {
			position: "absolute",
			left: tvEdge,
			top: tvTop,
			width: side,
			gap: 10
		});
		insert(__nsh_hv280, [
			() => tvPageTitle(f.kind === "movies" ? "Movies" : "Shows"),
			() => tvPill(id + "-source", f.source, { width: side }),
			() => f.category.label ? (() => {
				const __nsh_hv281 = element("view");
				prop(__nsh_hv281, "style", { gap: 4 });
				insert(__nsh_hv281, [
					() => tvText(() => "Category", 14, gMuted),
					() => tvPill(id + "-category", f.category, { width: side }),
					() => tvText(() => f.category.focused ? gJoin([f.previousCategory ? "▲ previous" : "", f.nextCategory ? "▼ next" : ""], "   ") || " " : " ", 14, gMuted)
				]);
				return __nsh_hv281;
			})() : null,
			() => tvText(() => picking ? "▶ titles" : "◀ categories", 14, gMuted)
		]);
		const __nsh_hv282 = element("view");
		prop(__nsh_hv282, "style", {
			position: "absolute",
			left,
			right: 48,
			top: tvTop,
			height: 40,
			flexDirection: "row",
			alignItems: "center",
			justifyContent: "space-between"
		});
		const __nsh_hv283 = element("view");
		prop(__nsh_hv283, "style", {
			flexDirection: "row",
			gap: 8
		});
		insert(__nsh_hv283, [() => f.tools.map((tool, n) => tvPill(id + "-tool-" + n, tool)), () => f.retry.run ? tvPill(id + "-retry", f.retry) : null]);
		append(__nsh_hv282, __nsh_hv283);
		insert(__nsh_hv282, () => tvText(() => f.status || (f.cards.length ? `${f.offset + 1}–${f.offset + f.cards.length}` + (f.hasMore ? " and more" : "") : ""), 14, gMuted, { flexShrink: 1 }), __nsh_hv283);
		append(__nsh_hv279, __nsh_hv280);
		append(__nsh_hv279, __nsh_hv282);
		insert(__nsh_hv279, () => f.cards.length ? (() => {
			const __nsh_hv284 = element("view");
			prop(__nsh_hv284, "testID", "uhf-tv-titles");
			prop(__nsh_hv284, "style", {
				position: "absolute",
				left,
				right: 0,
				top: 79,
				bottom: 0,
				overflow: "hidden"
			});
			const __nsh_hv285 = element("view");
			prop(__nsh_hv285, "style", {
				position: "absolute",
				left: 0,
				top: -lead * (tall + gap),
				gap
			});
			insert(__nsh_hv285, () => rows.map(({ row, cards }) => (() => {
				const __nsh_hv286 = element("view");
				prop(__nsh_hv286, "style", {
					flexDirection: "row",
					gap
				});
				insert(__nsh_hv286, () => cards.map((card, n) => tvTile(id + "-" + (row * columns + n), {
					...card,
					label: card.title
				}, card.select, f.offset + row * columns + n, width)));
				return __nsh_hv286;
			})()));
			append(__nsh_hv284, __nsh_hv285);
			return __nsh_hv284;
		})() : (() => {
			const __nsh_hv287 = element("view");
			prop(__nsh_hv287, "style", {
				position: "absolute",
				left,
				right: 48,
				top: 190,
				gap: 16,
				alignItems: "flex-start"
			});
			const __nsh_hv288 = element("text");
			prop(__nsh_hv288, "style", {
				color: gText,
				fontSize: 20,
				lineHeight: 28
			});
			insert(__nsh_hv288, () => f.emptyText || (f.loading ? "Loading titles…" : "No titles in this view"));
			append(__nsh_hv287, __nsh_hv288);
			insert(__nsh_hv287, () => f.emptyAction.run ? tvPill(id + "-empty-action", f.emptyAction, { tall: true }) : null);
			return __nsh_hv287;
		})());
		return __nsh_hv279;
	})();
}
function tvDetail(f) {
	const id = "uhf-" + f.kind, value = mPercent(f.completed, f.positionSecs, f.durationSecs);
	const strip = (items, shown) => tvLead(items.some((item) => item.focused) ? items : items.map((item) => ({ focused: !!item.selected })), shown, 1);
	const episode = 207, seasons = strip(f.seasons, 6), episodes = strip(f.episodes, 4);
	return (() => {
		const __nsh_hv289 = element("view");
		prop(__nsh_hv289, "testID", id + "-detail");
		prop(__nsh_hv289, "style", {
			flex: 1,
			minHeight: 0,
			backgroundColor: "#000000"
		});
		const __nsh_hv290 = element("view");
		prop(__nsh_hv290, "style", {
			position: "absolute",
			left: tvEdge,
			right: 48,
			top: tvTop,
			bottom: 0,
			gap: 8
		});
		const __nsh_hv291 = element("text");
		prop(__nsh_hv291, "accessible", true);
		prop(__nsh_hv291, "role", "header");
		prop(__nsh_hv291, "testID", "uhf-tv-title");
		prop(__nsh_hv291, "style", {
			color: gText,
			fontSize: 40,
			lineHeight: 48,
			fontWeight: "800",
			...tvOneLine
		});
		insert(__nsh_hv291, () => f.title);
		const __nsh_hv293 = element("view");
		prop(__nsh_hv293, "style", {
			flexDirection: "row",
			flexWrap: "wrap",
			gap: 10,
			paddingVertical: 6
		});
		insert(__nsh_hv293, () => f.actions.map((action, n) => tvPill(id + "-action-" + n, action, { tall: true })));
		append(__nsh_hv290, __nsh_hv291);
		append(__nsh_hv290, __nsh_hv293);
		insert(__nsh_hv290, [
			() => tvText(() => gJoin([f.metadata, mWatched(value)]), 16, "#D2D3DC"),
			() => f.plot ? (() => {
				const __nsh_hv292 = element("text");
				bindProp(__nsh_hv292, "style", () => ({
					color: gText,
					fontSize: 16,
					lineHeight: 22,
					maxWidth: 620,
					numberOfLines: f.episodes.length ? 2 : 6,
					textOverflow: "ellipsis"
				}));
				insert(__nsh_hv292, () => f.plot);
				return __nsh_hv292;
			})() : null,
			() => f.status ? tvText(() => f.status, 16, gText) : null
		], __nsh_hv293);
		insert(__nsh_hv290, [() => f.seasons.length ? (() => {
			const __nsh_hv294 = element("view");
			prop(__nsh_hv294, "style", {
				height: 40,
				overflow: "hidden",
				flexDirection: "row",
				gap: 8
			});
			insert(__nsh_hv294, () => f.seasons.slice(seasons).map((season, n) => tvPill(id + "-season-" + (seasons + n), season)));
			return __nsh_hv294;
		})() : null, () => f.episodes.length ? (() => {
			const __nsh_hv295 = element("view");
			prop(__nsh_hv295, "testID", "uhf-tv-episodes");
			prop(__nsh_hv295, "style", {
				height: 170,
				marginTop: 4,
				flexDirection: "row",
				gap: 12,
				overflow: "hidden",
				marginRight: -48
			});
			insert(__nsh_hv295, () => f.episodes.slice(episodes, episodes + 5).map((item, n) => tvTile(id + "-episode-" + (episodes + n), item, item.select ?? item.run, episodes + n, episode)));
			return __nsh_hv295;
		})() : null]);
		append(__nsh_hv289, __nsh_hv290);
		insert(__nsh_hv289, () => mBackdrop(), __nsh_hv290);
		return __nsh_hv289;
	})();
}
const tvLibraryPitch = 64;
function tvRecordings(f) {
	const id = "uhf-recordings", choosing = f.actions.length > 0;
	const top = 111, lead = tvLead(f.items, 6, 2);
	const note = f.error || f.status || f.notice && gJoin([
		f.notice.title,
		f.notice.description,
		...f.notice.lines
	]) || f.requirements;
	return (() => {
		const __nsh_hv296 = element("view");
		prop(__nsh_hv296, "testID", id);
		prop(__nsh_hv296, "style", {
			flex: 1,
			minHeight: 0,
			backgroundColor: tvInk
		});
		const __nsh_hv297 = element("view");
		prop(__nsh_hv297, "style", {
			position: "absolute",
			left: tvEdge,
			right: 48,
			top: tvTop
		});
		const __nsh_hv298 = element("text");
		bindProp(__nsh_hv298, "style", () => ({
			color: f.error ? "#FF9C93" : gMuted,
			fontSize: 14,
			lineHeight: 20,
			height: 40,
			numberOfLines: 2,
			textOverflow: "ellipsis"
		}));
		insert(__nsh_hv298, () => note || (f.items.length ? "OK plays   ·   ▶ options" : " "));
		append(__nsh_hv297, __nsh_hv298);
		insert(__nsh_hv297, () => tvPageTitle(f.title || "Recordings"), __nsh_hv298);
		const __nsh_hv299 = element("view");
		prop(__nsh_hv299, "testID", "uhf-tv-recordings");
		prop(__nsh_hv299, "style", {
			position: "absolute",
			left: tvEdge,
			top,
			width: 864,
			bottom: 0,
			overflow: "hidden"
		});
		const __nsh_hv300 = element("view");
		prop(__nsh_hv300, "style", {
			position: "absolute",
			left: 0,
			right: 0,
			top: -lead * tvLibraryPitch
		});
		insert(__nsh_hv300, () => f.items.map((item, n) => {
			const lit = item.focused && !choosing;
			return (() => {
				const __nsh_hv301 = element("view");
				prop(__nsh_hv301, "testID", lit ? "uhf-tv-focus" : void 0);
				bindProp(__nsh_hv301, "style", () => ({
					height: 56,
					marginBottom: 8,
					borderRadius: 12,
					flexDirection: "row",
					alignItems: "center",
					gap: 14,
					paddingHorizontal: 12,
					backgroundColor: lit ? gText : item.focused ? "#5A5560" : "#222127"
				}));
				const __nsh_hv302 = element("view");
				bindProp(__nsh_hv302, "style", () => ({
					width: 52,
					height: 38,
					borderRadius: 8,
					flexShrink: 0,
					alignItems: "center",
					justifyContent: "center",
					backgroundColor: rJewelColor(item.channelName || item.title)
				}));
				insert(__nsh_hv302, () => tvText(() => rInitials(item.channelName || item.title), 14, gText, { fontWeight: "800" }));
				const __nsh_hv303 = element("view");
				prop(__nsh_hv303, "style", {
					flex: 1,
					minWidth: 0
				});
				insert(__nsh_hv303, [() => tvText(() => item.title, 17, lit ? gInk : gText, { fontWeight: "700" }), () => tvText(() => gJoin([
					item.channelName,
					item.dateLabel,
					item.timeSpan,
					rFormatMeta(item.durationSecs, item.capturedMib),
					item.reason
				]), 14, lit ? "#464446" : gMuted)]);
				const __nsh_hv304 = element("view");
				prop(__nsh_hv304, "testID", id + "-" + n);
				prop(__nsh_hv304, "accessible", true);
				bindProp(__nsh_hv304, "role", () => item.select ? "button" : void 0);
				bindProp(__nsh_hv304, "accessibilityLabel", () => gJoin([
					item.title,
					item.statusLabel,
					item.channelName
				], ", "));
				bindProp(__nsh_hv304, "onPress", () => item.select);
				bindProp(__nsh_hv304, "onLongPress", () => item.options);
				prop(__nsh_hv304, "style", mFill);
				append(__nsh_hv301, __nsh_hv302);
				append(__nsh_hv301, __nsh_hv303);
				append(__nsh_hv301, __nsh_hv304);
				insert(__nsh_hv301, () => tvText(() => (item.playing ? "▶ " : "") + item.statusLabel, 14, lit ? gInk : item.playing ? tvRed : gText, {
					fontWeight: "700",
					flexShrink: 0,
					maxWidth: 180
				}), __nsh_hv304);
				return __nsh_hv301;
			})();
		}));
		append(__nsh_hv299, __nsh_hv300);
		append(__nsh_hv296, __nsh_hv297);
		append(__nsh_hv296, __nsh_hv299);
		insert(__nsh_hv296, [() => !f.items.length ? (() => {
			const __nsh_hv305 = element("view");
			prop(__nsh_hv305, "style", {
				position: "absolute",
				left: tvEdge,
				top: 200,
				width: 640
			});
			const __nsh_hv306 = element("text");
			prop(__nsh_hv306, "style", {
				color: gText,
				fontSize: 20,
				lineHeight: 28
			});
			insert(__nsh_hv306, () => f.emptyMessage || "No recordings yet");
			append(__nsh_hv305, __nsh_hv306);
			return __nsh_hv305;
		})() : null, () => choosing ? (() => {
			const __nsh_hv307 = element("view");
			prop(__nsh_hv307, "style", {
				...mFill,
				backgroundColor: "#000000A6"
			});
			const __nsh_hv308 = element("view");
			prop(__nsh_hv308, "testID", "uhf-tv-sheet");
			prop(__nsh_hv308, "style", {
				position: "absolute",
				right: 0,
				top: 0,
				bottom: 0,
				width: 340,
				paddingTop: tvTop,
				paddingLeft: 28,
				paddingRight: 48,
				paddingBottom: 27,
				gap: 10,
				backgroundColor: "#1B1A20"
			});
			const __nsh_hv309 = element("text");
			prop(__nsh_hv309, "accessible", true);
			prop(__nsh_hv309, "role", "header");
			prop(__nsh_hv309, "style", {
				color: gText,
				fontSize: 22,
				lineHeight: 28,
				fontWeight: "800",
				numberOfLines: 2,
				textOverflow: "ellipsis"
			});
			insert(__nsh_hv309, () => f.focusedTitle);
			append(__nsh_hv308, __nsh_hv309);
			insert(__nsh_hv308, [() => f.focusedStatus ? tvText(() => f.focusedStatus, 14, gMuted) : null, () => f.actions.map((action, n) => tvPill(id + "-action-" + n, action, {
				width: 244,
				tall: true
			}))]);
			append(__nsh_hv307, __nsh_hv308);
			return __nsh_hv307;
		})() : null]);
		return __nsh_hv296;
	})();
}
const api = 5;
const extensionTheme = {
	background: gInk,
	text: gText,
	muted: gMuted,
	accent: gText
};
const guideLayout = "backdrop";
const guidePreview = "corner";
const guideNavigation = "shelf";
const guideReturn = "direct";
const guideTv = "remote";
const guideRows = "fill";
function renderGuide(f) {
	return f.timeline || !f.rows.length || !f.covered && !f.switchPage ? renderSchedule(f) : mountedHome(() => f);
}
function guideView(f) {
	return behindDrawer(f) ? (() => {
		const __nsh_hv310 = element("view");
		prop(__nsh_hv310, "accessibilityElementsHidden", true);
		prop(__nsh_hv310, "style", {
			flex: 1,
			minHeight: 0
		});
		insert(__nsh_hv310, () => renderGuide(quietGuide(f)));
		return __nsh_hv310;
	})() : renderGuide(f);
}
function mountedTv(read, behind) {
	const page = computed(() => {
		const f = read();
		return !f.rows.length ? "empty" : f.timeline || !f.covered && !f.switchPage ? "guide" : "home";
	});
	let node;
	effect(() => {
		page();
		if (!behind()) node?.focus();
	});
	return (() => {
		const __nsh_hv311 = element("view");
		ref(node, __nsh_hv311) || (node = __nsh_hv311);
		bindProp(__nsh_hv311, "accessibilityElementsHidden", () => behind());
		prop(__nsh_hv311, "focusable", true);
		prop(__nsh_hv311, "style", {
			flex: 1,
			minHeight: 0
		});
		insert(__nsh_hv311, () => {
			const now = page();
			return untracked(() => now === "empty" ? tvEmpty(read) : now === "guide" ? tvGuide(read) : tvHome(read));
		});
		return __nsh_hv311;
	})();
}
function mountedGuide(live) {
	const behind = computed(() => behindDrawer(live()));
	const read = computed(() => behind() ? quietGuide(live()) : live());
	if (onTv()) return mountedTv(read, behind);
	const shape = computed(() => {
		const f = read();
		if (!f.timeline || !f.rows.length || f.emptyMessage || f.columnsWidth) return "";
		return [
			windowSize().width >= 740,
			windowSize().height < 590,
			besidePicture(pictureSlot(f))
		].join("/");
	});
	const home = computed(() => {
		const f = read();
		const { width, height } = windowSize();
		return !f.timeline && !f.covered && f.switchPage && f.rows.length ? [
			"home",
			f.columnsWidth,
			width,
			height
		].join("/") : "";
	});
	return (() => {
		const __nsh_hv312 = element("view");
		bindProp(__nsh_hv312, "accessibilityElementsHidden", () => behind());
		prop(__nsh_hv312, "style", {
			flex: 1,
			minHeight: 0
		});
		insert(__nsh_hv312, () => shape() ? untracked(() => renderSchedule(read(), read)) : home() ? untracked(() => mountedHome(read)) : renderGuide(read()));
		return __nsh_hv312;
	})();
}
function sectionRail({ items }) {
	return railFrame(items.length, (n) => items[n].bottom, (n) => {
		const item = items[n];
		return railButton(() => item, () => item.focused, (() => {
			const __nsh_hv313 = element("view");
			prop(__nsh_hv313, "testID", "uhf-rail-" + n);
			prop(__nsh_hv313, "accessible", true);
			prop(__nsh_hv313, "role", "tab");
			bindProp(__nsh_hv313, "accessibilityLabel", () => item.label);
			bindProp(__nsh_hv313, "accessibilityState", () => ({ selected: item.selected }));
			bindProp(__nsh_hv313, "onPress", () => item.run);
			prop(__nsh_hv313, "style", {
				position: "absolute",
				left: 0,
				right: 0,
				top: 0,
				bottom: 0,
				borderRadius: 25
			});
			return __nsh_hv313;
		})());
	}, 6);
}
const onTv = () => platform.idiom === "tv";
const media = (f) => !onTv() ? renderMedia(f) : f.page === "detail" ? tvDetail(f) : tvBrowse(f);
const recordings = (f) => onTv() ? tvRecordings(f) : renderRecordings(f);
const views = {
	guide: guideView,
	movies: media,
	shows: media,
	recordings
};

//#endregion
export { api, extensionTheme, guideLayout, guideNavigation, guidePreview, guideReturn, guideRows, guideTv, mountedGuide, sectionRail, views };