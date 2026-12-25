import { append, bindProp, component, each, element, insert, list, prop, ref, spread, text } from "nsh:rt";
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
const api = 5;
const gInk = "#000000";
const gSurface = "#19191C";
const gText = "#FFFFFF";
const gMuted = "#B4B4BE";
const gLive = "#FF4D5E";
const extensionTheme = {
	background: gInk,
	text: gText,
	muted: gMuted,
	accent: gText
};
function gHash(text) {
	let hash = 7;
	for (let i = 0; i < text.length; i++) hash = hash * 31 + text.charCodeAt(i) >>> 0;
	return (hash ^ hash >>> 13) >>> 0;
}
function gJoin(parts, separator = "  ·  ") {
	return parts.filter(Boolean).join(separator);
}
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
const backSize = 48;
const backLeft = 20;
const backTop = 16;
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
function gListing(row) {
	return row?.state === "title" && row.title ? row : {
		title: "",
		timeSpan: "",
		live: false
	};
}
const onPhone = () => windowSize().width < 600 || windowSize().height < 450;
function gSummary(read, wide, beside, slotHeight) {
	const current = computed(() => read().rows.find((row) => row.focused));
	const listing = () => gListing(current());
	const short = !beside || windowSize().height < 590;
	const size = short ? 21 : wide ? 29 : 23;
	if (beside && onPhone()) {
		const upright = windowSize().width < 600;
		return (() => {
			const __nsh_hv10 = element("view");
			prop(__nsh_hv10, "testID", "uhf-summary");
			prop(__nsh_hv10, "style", {
				height: upright ? slotHeight : 46,
				flexShrink: 0,
				overflow: "hidden",
				justifyContent: "center",
				gap: 3
			});
			const __nsh_hv11 = element("text");
			prop(__nsh_hv11, "style", {
				fontSize: 13,
				lineHeight: 17,
				color: "#D2D3DC",
				numberOfLines: 1,
				textOverflow: "ellipsis"
			});
			insert(__nsh_hv11, () => gJoin([listing().title ? read().channel : "", listing().timeSpan]) || " ");
			const __nsh_hv12 = element("text");
			prop(__nsh_hv12, "accessible", true);
			prop(__nsh_hv12, "role", "header");
			prop(__nsh_hv12, "style", {
				color: gText,
				fontSize: 18,
				lineHeight: 23,
				fontWeight: "700",
				numberOfLines: upright ? 2 : 1,
				textOverflow: "ellipsis"
			});
			insert(__nsh_hv12, () => listing().title || read().channel || read().groups.label);
			append(__nsh_hv10, __nsh_hv11);
			append(__nsh_hv10, __nsh_hv12);
			insert(__nsh_hv10, () => upright ? (() => {
				const __nsh_hv13 = element("text");
				prop(__nsh_hv13, "style", {
					fontSize: 13,
					lineHeight: 17,
					color: gMuted,
					numberOfLines: 1,
					textOverflow: "ellipsis"
				});
				insert(__nsh_hv13, () => read().next.title ? "Next  ·  " + read().next.title : " ");
				return __nsh_hv13;
			})() : null);
			return __nsh_hv10;
		})();
	}
	return (() => {
		const __nsh_hv14 = element("view");
		prop(__nsh_hv14, "style", {
			height: short ? 108 : 168,
			flexShrink: 0,
			overflow: "hidden",
			justifyContent: "center",
			gap: 5
		});
		const __nsh_hv15 = element("text");
		prop(__nsh_hv15, "style", {
			fontSize: 14,
			color: "#D2D3DC",
			numberOfLines: 1,
			textOverflow: "ellipsis"
		});
		insert(__nsh_hv15, () => gJoin([
			listing().title ? read().channel : "",
			read().source,
			listing().timeSpan
		]) || " ");
		const __nsh_hv16 = element("text");
		prop(__nsh_hv16, "accessible", true);
		prop(__nsh_hv16, "role", "header");
		prop(__nsh_hv16, "style", {
			color: gText,
			fontSize: size,
			height: size + 8,
			fontWeight: "700",
			numberOfLines: 1,
			textOverflow: "ellipsis"
		});
		insert(__nsh_hv16, () => listing().title || read().channel || read().groups.label);
		const __nsh_hv17 = element("text");
		prop(__nsh_hv17, "style", {
			color: "#C4C4CF",
			fontSize: short ? 14 : 16,
			lineHeight: 21,
			height: short ? 21 : 42,
			numberOfLines: short ? 1 : 2,
			textOverflow: "ellipsis"
		});
		insert(__nsh_hv17, () => listing().title && read().description || " ");
		const __nsh_hv18 = element("text");
		prop(__nsh_hv18, "style", {
			fontSize: 13,
			color: gMuted,
			numberOfLines: 1,
			textOverflow: "ellipsis"
		});
		insert(__nsh_hv18, () => read().next.title ? "Next  ·  " + gJoin([read().next.title, read().next.timeSpan]) : " ");
		append(__nsh_hv14, __nsh_hv15);
		append(__nsh_hv14, __nsh_hv16);
		append(__nsh_hv14, __nsh_hv17);
		append(__nsh_hv14, __nsh_hv18);
		return __nsh_hv14;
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
			const __nsh_hv19 = element("view");
			bindProp(__nsh_hv19, "style", () => ({
				...mFill,
				pointerEvents: "none",
				backgroundColor: playing() ? veil : color
			}));
			return __nsh_hv19;
		})();
		const fill = {
			position: "absolute",
			backgroundColor: color,
			pointerEvents: "none"
		};
		return [
			(() => {
				const __nsh_hv20 = element("view");
				prop(__nsh_hv20, "style", {
					...fill,
					top: 0,
					left: 0,
					right: 0,
					height: y
				});
				return __nsh_hv20;
			})(),
			(() => {
				const __nsh_hv21 = element("view");
				prop(__nsh_hv21, "style", {
					...fill,
					top: y,
					left: 0,
					width: x,
					height
				});
				return __nsh_hv21;
			})(),
			(() => {
				const __nsh_hv22 = element("view");
				prop(__nsh_hv22, "style", {
					...fill,
					top: y,
					left: x + width,
					right: 0,
					height
				});
				return __nsh_hv22;
			})(),
			(() => {
				const __nsh_hv23 = element("view");
				prop(__nsh_hv23, "style", {
					...fill,
					top: y + height,
					left: 0,
					right: 0,
					bottom: 0
				});
				return __nsh_hv23;
			})()
		];
	};
}
function pictureButton(read, slot) {
	const playing = computed(() => read().preview.playing);
	const focused = computed(() => read().preview.focused);
	return (() => {
		const __nsh_hv24 = element("view");
		prop(__nsh_hv24, "testID", "uhf-picture");
		bindProp(__nsh_hv24, "style", () => ({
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
		insert(__nsh_hv24, [() => playing() ? null : gLine("Nothing playing", 15), () => offerHit("uhf-picture-open", () => read().preview.open, () => "Back to the player", 0, () => ({
			disabled: !read().preview.open,
			selected: false
		}))]);
		return __nsh_hv24;
	})();
}
const channelWidth = 106;
const menuWidth = 44;
const columnGap = 6;
const rowGap = 6;
const stationWidth = (wide) => wide ? channelWidth : 82;
const rowHeight = (wide) => wide ? 64 : 72;
function gHeading(read, wide, theme, drift, measure) {
	return (() => {
		const __nsh_hv25 = element("view");
		prop(__nsh_hv25, "style", {
			height: 30,
			flexShrink: 0,
			flexDirection: "row",
			alignItems: "center",
			gap: columnGap
		});
		const __nsh_hv26 = element("view");
		bindProp(__nsh_hv26, "style", () => ({ width: stationWidth(wide) }));
		const __nsh_hv27 = element("text");
		prop(__nsh_hv27, "style", {
			fontSize: 14,
			color: gText,
			numberOfLines: 1,
			textOverflow: "ellipsis"
		});
		insert(__nsh_hv27, () => read().time || "Channel");
		append(__nsh_hv26, __nsh_hv27);
		const __nsh_hv28 = element("view");
		prop(__nsh_hv28, "onLayout", (e) => measure(e.bounds.size.width));
		prop(__nsh_hv28, "style", {
			flex: 1,
			minWidth: 0,
			overflow: "hidden"
		});
		const __nsh_hv29 = element("view");
		prop(__nsh_hv29, "testID", "uhf-time");
		prop(__nsh_hv29, "accessible", true);
		prop(__nsh_hv29, "role", "adjustable");
		prop(__nsh_hv29, "accessibilityLabel", "Guide time");
		bindProp(__nsh_hv29, "accessibilityValue", () => ({ text: read().time || "" }));
		prop(__nsh_hv29, "accessibilityActions", [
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
		prop(__nsh_hv29, "onAccessibilityAction", (e) => {
			const f = read();
			const run = {
				increment: f.later,
				decrement: f.earlier,
				more: f.rowsDown,
				previous: f.rowsUp
			}[e.actionName];
			run?.();
		});
		bindProp(__nsh_hv29, "style", () => ({
			flexDirection: "row",
			left: drift()
		}));
		insert(__nsh_hv29, () => airRuler(() => read().time || "", wide, theme));
		append(__nsh_hv28, __nsh_hv29);
		const __nsh_hv30 = element("view");
		prop(__nsh_hv30, "style", { width: menuWidth });
		append(__nsh_hv25, __nsh_hv26);
		append(__nsh_hv25, __nsh_hv28);
		append(__nsh_hv25, __nsh_hv30);
		return __nsh_hv25;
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
const nowColor = "#FF4767";
const devicePixels = (points) => Math.max(1, Math.round(points * pixelRatio())) / pixelRatio();
function airRuler(time, wide, theme) {
	const scale = computed(() => airScale(time(), wide));
	const dot = 7, now = airNow(time, wide);
	return (() => {
		const __nsh_hv31 = element("view");
		prop(__nsh_hv31, "testID", "uhf-ruler");
		bindProp(__nsh_hv31, "style", () => ({
			flex: 1,
			minWidth: 0,
			height: theme().bodySize + 12,
			pointerEvents: "none",
			overflow: "hidden"
		}));
		insert(__nsh_hv31, [() => scale().halves.map((offset, i) => (() => {
			const __nsh_hv32 = element("view");
			prop(__nsh_hv32, "testID", "uhf-ruler-tick-" + i);
			bindProp(__nsh_hv32, "style", () => ({
				position: "absolute",
				top: 0,
				left: scale().at(offset),
				width: scale().at(30)
			}));
			const __nsh_hv33 = element("text");
			bindProp(__nsh_hv33, "style", () => ({
				color: theme().text,
				fontSize: theme().bodySize,
				fontWeight: "600",
				numberOfLines: 1,
				textOverflow: "ellipsis"
			}));
			insert(__nsh_hv33, () => scale().label(offset));
			append(__nsh_hv32, __nsh_hv33);
			return __nsh_hv32;
		})()), () => now() === void 0 ? null : (() => {
			const __nsh_hv34 = element("view");
			prop(__nsh_hv34, "testID", "uhf-ruler-now");
			bindProp(__nsh_hv34, "style", () => ({
				position: "absolute",
				bottom: 0,
				height: dot,
				width: dot,
				borderRadius: dot / 2,
				left: scale().at(now()),
				marginLeft: now() ? (devicePixels(2) - dot) / 2 : 0,
				backgroundColor: nowColor
			}));
			return __nsh_hv34;
		})()]);
		return __nsh_hv31;
	})();
}
function airNow(time, wide) {
	const beat = signal(0);
	const timer = setInterval(() => beat.set(untracked(beat) + 1), 15e3);
	cleanup(() => clearInterval(timer));
	return computed(() => {
		beat();
		const label = time().trim(), minutes = /^\d/.test(label) ? clockMinutes(label) : void 0;
		if (minutes === void 0) return;
		const clock = /* @__PURE__ */ new Date(), now = clock.getHours() * 60 + clock.getMinutes() - minutes + minutes % 30;
		return now >= 0 && now < (wide ? 90 : 60) ? now : void 0;
	});
}
function airLines(time, wide, drift) {
	const scale = computed(() => airScale(time(), wide));
	const now = airNow(time, wide);
	const halves = computed(() => scale().halves.filter((offset) => now() === void 0 || Math.abs(offset - now()) > 2));
	return (() => {
		const __nsh_hv35 = element("view");
		prop(__nsh_hv35, "testID", "uhf-lines");
		prop(__nsh_hv35, "accessibilityElementsHidden", true);
		bindProp(__nsh_hv35, "style", () => ({
			position: "absolute",
			top: 0,
			bottom: 0,
			left: stationWidth(wide) + columnGap,
			right: 50,
			overflow: "hidden",
			pointerEvents: "none"
		}));
		const __nsh_hv36 = element("view");
		bindProp(__nsh_hv36, "style", () => ({
			flex: 1,
			left: drift()
		}));
		insert(__nsh_hv36, [() => halves().map((offset) => (() => {
			const __nsh_hv37 = element("view");
			prop(__nsh_hv37, "testID", "uhf-line-" + offset);
			bindProp(__nsh_hv37, "style", () => ({
				position: "absolute",
				top: 0,
				bottom: 0,
				width: devicePixels(1),
				left: scale().at(offset),
				backgroundColor: "#FFFFFF2E"
			}));
			return __nsh_hv37;
		})()), () => now() === void 0 ? null : (() => {
			const __nsh_hv38 = element("view");
			prop(__nsh_hv38, "testID", "uhf-now-line");
			bindProp(__nsh_hv38, "style", () => ({
				position: "absolute",
				top: 0,
				bottom: 0,
				width: devicePixels(2),
				left: scale().at(now()),
				backgroundColor: nowColor
			}));
			return __nsh_hv38;
		})()]);
		append(__nsh_hv35, __nsh_hv36);
		return __nsh_hv35;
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
			const __nsh_hv39 = element("view");
			prop(__nsh_hv39, "testID", "uhf-airtime-" + index + "-" + kind);
			bindProp(__nsh_hv39, "style", () => ({
				position: "absolute",
				top: 5,
				bottom: 5,
				left: scale().at(part.start),
				width: scale().at(length),
				paddingRight: 2
			}));
			const __nsh_hv40 = element("view");
			bindProp(__nsh_hv40, "style", () => ({
				flex: 1,
				overflow: "hidden",
				justifyContent: "center",
				borderRadius: 4,
				backgroundColor: picked() ? theme().accent : theme().surface
			}));
			insert(__nsh_hv40, [() => length >= 8 ? (() => {
				const __nsh_hv41 = element("text");
				bindProp(__nsh_hv41, "style", () => ({
					...text,
					marginHorizontal: theme().gap,
					color: picked() ? theme().onAccent : theme().text,
					fontSize: theme().bodySize,
					fontWeight: "600"
				}));
				insert(__nsh_hv41, () => part.title);
				return __nsh_hv41;
			})() : null, () => length >= 15 && wide && part.time ? (() => {
				const __nsh_hv42 = element("text");
				bindProp(__nsh_hv42, "style", () => ({
					...text,
					marginHorizontal: theme().gap,
					color: picked() ? theme().onAccent : theme().muted,
					fontSize: theme().bodySize
				}));
				insert(__nsh_hv42, () => part.time);
				return __nsh_hv42;
			})() : null]);
			append(__nsh_hv39, __nsh_hv40);
			return __nsh_hv39;
		})();
	};
	return (() => {
		const __nsh_hv43 = element("view");
		prop(__nsh_hv43, "testID", "uhf-airtime-" + index);
		prop(__nsh_hv43, "style", {
			flex: 1,
			minWidth: 0,
			justifyContent: "center"
		});
		insert(__nsh_hv43, () => {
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
				const __nsh_hv44 = element("text");
				bindProp(__nsh_hv44, "style", () => ({
					...text,
					marginHorizontal: theme().gap,
					fontSize: theme().bodySize,
					color: theme().muted
				}));
				insert(__nsh_hv44, untimed || "Schedule unavailable");
				return __nsh_hv44;
			})() : null];
		});
		return __nsh_hv43;
	})();
}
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
const mFill = {
	position: "absolute",
	top: 0,
	right: 0,
	bottom: 0,
	left: 0
};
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
		const __nsh_hv45 = element("view");
		prop(__nsh_hv45, "accessible", false);
		prop(__nsh_hv45, "style", {
			...mFill,
			overflow: "hidden",
			pointerEvents: "none"
		});
		const __nsh_hv46 = element("view");
		prop(__nsh_hv46, "accessible", false);
		prop(__nsh_hv46, "style", {
			...mFill,
			backgroundImage: `linear-gradient(to right, ${mInk} 0%, ${tint} 100%)`
		});
		append(__nsh_hv45, __nsh_hv46);
		insert(__nsh_hv45, () => shades.map((shade) => (() => {
			const __nsh_hv47 = element("view");
			prop(__nsh_hv47, "accessible", false);
			prop(__nsh_hv47, "style", {
				...mFill,
				backgroundImage: shade
			});
			return __nsh_hv47;
		})()));
		return __nsh_hv45;
	})();
}
function mBackdrop() {
	return mPhoto(0, [`linear-gradient(to right, ${mInk}CC 0%, ${mInk}8C 36%, ${mInk}1A 70%, ${mInk}00 100%)`, `linear-gradient(to bottom, ${mInk}73 0%, ${mInk}00 20%, ${mInk}33 42%, ${mInk}D9 68%, ${mInk} 88%)`]);
}
function mCardArt(index, value) {
	return (() => {
		const __nsh_hv48 = element("view");
		prop(__nsh_hv48, "style", {
			width: "100%",
			aspectRatio: 2.1,
			overflow: "hidden",
			backgroundColor: mBlank
		});
		insert(__nsh_hv48, [() => mPhoto(1 + index % 6, [`linear-gradient(to bottom, ${mInk}00 60%, ${mInk}59 100%)`]), () => value ? (() => {
			const __nsh_hv49 = element("view");
			prop(__nsh_hv49, "style", {
				position: "absolute",
				right: 0,
				bottom: 0,
				left: 0,
				height: 4,
				backgroundColor: "#FFFFFF59"
			});
			const __nsh_hv50 = element("view");
			prop(__nsh_hv50, "style", {
				height: 4,
				width: `${value}%`,
				backgroundColor: mText
			});
			append(__nsh_hv49, __nsh_hv50);
			return __nsh_hv49;
		})() : null]);
		return __nsh_hv48;
	})();
}
function mCardText(title, value, focused, compact = false) {
	return (() => {
		const __nsh_hv51 = element("view");
		prop(__nsh_hv51, "style", {
			paddingHorizontal: compact ? 6 : 14,
			paddingVertical: compact ? 7 : 10,
			gap: 2,
			minHeight: 62
		});
		const __nsh_hv52 = element("text");
		prop(__nsh_hv52, "style", {
			color: focused ? mInk : mText,
			fontSize: compact ? 15 : 17,
			fontWeight: "600",
			numberOfLines: 2,
			textOverflow: "ellipsis"
		});
		insert(__nsh_hv52, title);
		append(__nsh_hv51, __nsh_hv52);
		insert(__nsh_hv51, () => value ? (() => {
			const __nsh_hv53 = element("text");
			prop(__nsh_hv53, "style", {
				color: focused ? "#4A4648" : mDim,
				fontSize: compact ? 12 : 14,
				fontWeight: "500",
				numberOfLines: 1,
				textOverflow: "ellipsis"
			});
			insert(__nsh_hv53, () => mWatched(value));
			return __nsh_hv53;
		})() : null);
		return __nsh_hv51;
	})();
}
function mPill({ id, label, name, run, focused, selected, destructive, large, wide }) {
	if (!run && !label) return null;
	const reveal = mReveal(focused);
	return (() => {
		const __nsh_hv54 = element("view");
		prop(__nsh_hv54, "testID", id);
		prop(__nsh_hv54, "accessible", true);
		prop(__nsh_hv54, "role", "button");
		prop(__nsh_hv54, "accessibilityLabel", name ?? label);
		prop(__nsh_hv54, "accessibilityState", {
			disabled: !run,
			selected: !!selected
		});
		prop(__nsh_hv54, "onPress", run);
		prop(__nsh_hv54, "hoverStyle", run ? { opacity: .84 } : void 0);
		((__nsh_ho, __nsh_hk) => ref(__nsh_ho[__nsh_hk], __nsh_hv54) || (__nsh_ho[__nsh_hk] = __nsh_hv54))(reveal, "ref");
		bindProp(__nsh_hv54, "onLayout", () => reveal.onLayout);
		prop(__nsh_hv54, "style", {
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
		const __nsh_hv55 = element("text");
		prop(__nsh_hv55, "style", {
			color: focused ? destructive ? "#9E1B12" : mInk : !run ? mDim : destructive ? mRed : mText,
			fontSize: large ? 19 : 16,
			fontWeight: focused || selected || large ? "600" : "500",
			numberOfLines: 1,
			textOverflow: "ellipsis"
		});
		insert(__nsh_hv55, destructive ? "! " + label : label);
		append(__nsh_hv54, __nsh_hv55);
		return __nsh_hv54;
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
		const __nsh_hv56 = element("view");
		prop(__nsh_hv56, "style", mRow);
		insert(__nsh_hv56, [() => mStep(id + "-previous", "‹ Previous", previous), () => mStep(id + "-next", "Next ›", next)]);
		return __nsh_hv56;
	})() : null;
}
function mTitle(text, size, lines = 1) {
	return (() => {
		const __nsh_hv57 = element("text");
		prop(__nsh_hv57, "accessible", true);
		prop(__nsh_hv57, "role", "header");
		prop(__nsh_hv57, "style", {
			color: mText,
			fontSize: size,
			fontWeight: size > 40 ? "800" : "600",
			numberOfLines: lines,
			textOverflow: "ellipsis"
		});
		insert(__nsh_hv57, text);
		return __nsh_hv57;
	})();
}
function mShelf(text) {
	return (() => {
		const __nsh_hv58 = element("text");
		prop(__nsh_hv58, "accessible", true);
		prop(__nsh_hv58, "role", "header");
		prop(__nsh_hv58, "style", {
			color: mDim,
			fontSize: 21,
			fontWeight: "600",
			numberOfLines: 1
		});
		insert(__nsh_hv58, text);
		return __nsh_hv58;
	})();
}
function mNote(text) {
	return text ? (() => {
		const __nsh_hv59 = element("text");
		prop(__nsh_hv59, "style", {
			color: mSoft,
			fontSize: 17,
			fontWeight: "500"
		});
		insert(__nsh_hv59, text);
		return __nsh_hv59;
	})() : null;
}
function mBody(text) {
	return text ? (() => {
		const __nsh_hv60 = element("text");
		prop(__nsh_hv60, "style", {
			color: mText,
			fontSize: 17
		});
		insert(__nsh_hv60, text);
		return __nsh_hv60;
	})() : null;
}
function mTop(id, label, close) {
	return [() => backChevron(id + "-close", close.run), (() => {
		const __nsh_hv61 = element("view");
		prop(__nsh_hv61, "style", { marginHorizontal: 8 });
		insert(__nsh_hv61, () => mTitle(label, 24));
		return __nsh_hv61;
	})()];
}
function mPercent(completed, position, duration) {
	if (completed) return 100;
	if (typeof position !== "number" || typeof duration !== "number" || !Number.isFinite(position) || !Number.isFinite(duration) || position <= 0 || duration <= 0) return 0;
	return Math.max(1, Math.min(99, Math.floor(position / duration * 100)));
}
function mWatched(value) {
	return value === 100 ? "Watched" : value ? `${value}% watched` : "";
}
function mProgress(value) {
	return value ? (() => {
		const __nsh_hv62 = element("view");
		prop(__nsh_hv62, "style", { gap: 5 });
		const __nsh_hv63 = element("text");
		prop(__nsh_hv63, "style", {
			color: mSoft,
			fontSize: 13,
			fontWeight: "600",
			numberOfLines: 1
		});
		insert(__nsh_hv63, () => mWatched(value));
		const __nsh_hv64 = element("view");
		prop(__nsh_hv64, "style", {
			height: 3,
			borderRadius: 2,
			overflow: "hidden",
			backgroundColor: "#FFFFFF4D"
		});
		const __nsh_hv65 = element("view");
		prop(__nsh_hv65, "style", {
			height: 3,
			width: `${value}%`,
			backgroundColor: mText
		});
		append(__nsh_hv64, __nsh_hv65);
		append(__nsh_hv62, __nsh_hv63);
		append(__nsh_hv62, __nsh_hv64);
		return __nsh_hv62;
	})() : null;
}
function mCard(id, card, index, art, compact) {
	const value = mPercent(card.completed, card.positionSecs, card.durationSecs);
	const reveal = mReveal(card.focused);
	return (() => {
		const __nsh_hv66 = element("view");
		prop(__nsh_hv66, "testID", id + "-" + index);
		prop(__nsh_hv66, "accessible", true);
		bindProp(__nsh_hv66, "role", () => card.select ? "button" : void 0);
		bindProp(__nsh_hv66, "accessibilityLabel", () => [card.title, mWatched(value)].filter(Boolean).join(", "));
		bindProp(__nsh_hv66, "onPress", () => card.select);
		bindProp(__nsh_hv66, "hoverStyle", () => card.select ? { opacity: .84 } : void 0);
		((__nsh_ho, __nsh_hk) => ref(__nsh_ho[__nsh_hk], __nsh_hv66) || (__nsh_ho[__nsh_hk] = __nsh_hv66))(reveal, "ref");
		bindProp(__nsh_hv66, "onLayout", () => reveal.onLayout);
		bindProp(__nsh_hv66, "style", () => ({
			flex: 1,
			minWidth: 0,
			borderWidth: 3,
			borderRadius: 18,
			borderColor: card.focused ? mText : "#00000000",
			backgroundColor: card.focused ? mText : mCaption,
			overflow: "hidden"
		}));
		insert(__nsh_hv66, [() => mCardArt(art, value), () => mCardText(card.title, value, card.focused, compact)]);
		return __nsh_hv66;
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
		const __nsh_hv67 = element("view");
		prop(__nsh_hv67, "testID", id);
		bindProp(__nsh_hv67, "style", () => ({
			width: windowSize().width,
			height: windowSize().height,
			minHeight: 0,
			backgroundColor: mInk
		}));
		const __nsh_hv68 = element("view");
		prop(__nsh_hv68, "style", {
			...mRow,
			justifyContent: "space-between",
			paddingLeft: backLeft,
			paddingRight: compact ? 12 : 24,
			paddingTop: backTop,
			paddingBottom: 8
		});
		const __nsh_hv69 = element("view");
		prop(__nsh_hv69, "style", mRow);
		insert(__nsh_hv69, () => mTop(id, f.kind === "movies" ? "Movies" : "Shows", f.close));
		append(__nsh_hv68, __nsh_hv69);
		insert(__nsh_hv68, [() => f.tabs.length || f.tools.length ? (() => {
			const __nsh_hv70 = element("view");
			prop(__nsh_hv70, "style", {
				...mRow,
				maxWidth: "100%"
			});
			insert(__nsh_hv70, [() => f.tabs.map((tab, index) => mAction(id + "-tab-" + index, tab)), () => f.tools.map((tool, index) => mAction(id + "-tool-" + index, tool))]);
			return __nsh_hv70;
		})() : null, pinPager ? pager : null]);
		const __nsh_hv71 = element("scroll");
		prop(__nsh_hv71, "style", {
			flex: 1,
			minHeight: 0
		});
		prop(__nsh_hv71, "contentStyle", {
			paddingHorizontal: gutter,
			paddingTop: compact ? 10 : 20,
			paddingBottom: 32,
			gap: compact ? 10 : 14
		});
		const __nsh_hv73 = element("view");
		prop(__nsh_hv73, "style", mRow);
		insert(__nsh_hv73, [
			() => mAction(id + "-source", f.source, "Source"),
			() => mStep(id + "-category-previous", "‹ Category", f.previousCategory),
			() => mAction(id + "-category", f.category, "Categories"),
			() => mStep(id + "-category-next", "Category ›", f.nextCategory)
		]);
		const __nsh_hv78 = element("view");
		prop(__nsh_hv78, "style", mRow);
		insert(__nsh_hv78, [
			() => mAction(id + "-empty-action", f.emptyAction),
			() => f.retry?.run ? mAction(id + "-retry", f.retry, "Retry") : null,
			() => f.loadMore?.run ? mAction(id + "-load-more", f.loadMore, "Load more") : null
		]);
		append(__nsh_hv71, __nsh_hv73);
		append(__nsh_hv71, __nsh_hv78);
		insert(__nsh_hv71, [() => f.searchVisible ? mNote("Search is open") : null, () => f.heroTitle || f.heroMetadata || f.status ? (() => {
			const __nsh_hv72 = element("view");
			prop(__nsh_hv72, "style", {
				width: "100%",
				maxWidth: 680,
				paddingTop: compact ? 18 : 110,
				paddingBottom: 14,
				gap: 10
			});
			insert(__nsh_hv72, [
				() => f.heroTitle ? mTitle(f.heroTitle, compact ? 34 : 60, 2) : null,
				() => mNote(f.heroMetadata),
				() => mBody(f.status)
			]);
			return __nsh_hv72;
		})() : null], __nsh_hv73);
		insert(__nsh_hv71, [
			() => count || !pinPager && pager ? (() => {
				const __nsh_hv74 = element("view");
				prop(__nsh_hv74, "style", {
					...mRow,
					justifyContent: "space-between",
					paddingTop: 8
				});
				insert(__nsh_hv74, [() => count ? mShelf(count) : (() => {
					return element("view");
				})(), pinPager ? null : pager]);
				return __nsh_hv74;
			})() : null,
			() => Array.from({ length: Math.ceil(f.cards.length / columns) }, (_, row) => (() => {
				const __nsh_hv76 = element("view");
				prop(__nsh_hv76, "style", {
					flexDirection: "row",
					alignItems: "flex-start",
					gap
				});
				insert(__nsh_hv76, () => Array.from({ length: columns }, (_, column) => {
					const index = row * columns + column;
					const card = f.cards[index];
					return card ? mCard(id, card, index, f.offset + index, smallCards) : (() => {
						const __nsh_hv77 = element("view");
						prop(__nsh_hv77, "style", {
							flex: 1,
							minWidth: 0
						});
						return __nsh_hv77;
					})();
				}));
				return __nsh_hv76;
			})()),
			() => empty ? mBody(f.emptyText || (f.loading ? "Loading titles…" : "No titles in this view")) : null
		], __nsh_hv78);
		append(__nsh_hv67, __nsh_hv68);
		append(__nsh_hv67, __nsh_hv71);
		insert(__nsh_hv67, () => mBackdrop(), __nsh_hv68);
		return __nsh_hv67;
	})();
}
function mEpisode(id, episode, index, width) {
	const reveal = mReveal(episode.focused);
	const value = mPercent(episode.completed, episode.positionSecs, episode.durationSecs);
	return (() => {
		const __nsh_hv79 = element("view");
		((__nsh_ho, __nsh_hk) => ref(__nsh_ho[__nsh_hk], __nsh_hv79) || (__nsh_ho[__nsh_hk] = __nsh_hv79))(reveal, "ref");
		bindProp(__nsh_hv79, "onLayout", () => reveal.onLayout);
		bindProp(__nsh_hv79, "style", () => ({
			width,
			flexShrink: 0,
			borderWidth: 3,
			borderRadius: 18,
			borderColor: episode.focused ? mText : episode.selected ? "#FFFFFF80" : "#00000000",
			backgroundColor: episode.focused ? mText : mCaption,
			overflow: "hidden"
		}));
		const __nsh_hv80 = element("view");
		prop(__nsh_hv80, "testID", id);
		prop(__nsh_hv80, "accessible", true);
		bindProp(__nsh_hv80, "role", () => episode.select || episode.run ? "button" : void 0);
		bindProp(__nsh_hv80, "accessibilityLabel", () => episode.label);
		bindProp(__nsh_hv80, "accessibilityState", () => ({ selected: episode.selected }));
		bindProp(__nsh_hv80, "onPress", () => episode.select ?? episode.run);
		bindProp(__nsh_hv80, "hoverStyle", () => episode.select ?? episode.run ? { opacity: .84 } : void 0);
		insert(__nsh_hv80, [() => mCardArt(index, value), () => mCardText(episode.label, value, episode.focused)]);
		append(__nsh_hv79, __nsh_hv80);
		insert(__nsh_hv79, () => episode.select && episode.run ? (() => {
			const __nsh_hv81 = element("view");
			prop(__nsh_hv81, "style", {
				paddingHorizontal: 12,
				paddingBottom: 12,
				alignItems: "flex-start"
			});
			insert(__nsh_hv81, () => mPill({
				id: id + "-play",
				label: "Play",
				name: "Play " + episode.label,
				run: episode.run
			}));
			return __nsh_hv81;
		})() : null);
		return __nsh_hv79;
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
		const __nsh_hv82 = element("view");
		prop(__nsh_hv82, "testID", id + "-detail");
		prop(__nsh_hv82, "style", {
			flex: 1,
			minHeight: 0,
			backgroundColor: mInk
		});
		const __nsh_hv83 = element("view");
		prop(__nsh_hv83, "style", {
			...mRow,
			paddingLeft: backLeft,
			paddingRight: gutter,
			paddingTop: backTop,
			paddingBottom: 8
		});
		insert(__nsh_hv83, () => mTop(id, f.kind === "movies" ? "Movies" : "Shows", f.close));
		const __nsh_hv84 = element("scroll");
		prop(__nsh_hv84, "style", {
			flex: 1,
			minHeight: 0
		});
		prop(__nsh_hv84, "contentStyle", {
			paddingHorizontal: gutter,
			paddingTop: compact ? 8 : 20,
			paddingBottom: 32,
			gap: compact ? 12 : 20
		});
		const __nsh_hv85 = element("view");
		bindProp(__nsh_hv85, "style", () => ({
			width: "100%",
			maxWidth: 560,
			paddingTop: compact ? 16 : f.kind === "movies" ? 150 : 60,
			gap: 12
		}));
		insert(__nsh_hv85, [
			() => mTitle(f.title, compact ? 36 : 64, 3),
			() => mNote(f.metadata),
			() => compact ? null : mBody(f.plot),
			() => mBody(f.status),
			() => mProgress(mPercent(f.completed, f.positionSecs, f.durationSecs))
		]);
		append(__nsh_hv84, __nsh_hv85);
		insert(__nsh_hv84, [
			() => f.actions.length ? (() => {
				const __nsh_hv86 = element("view");
				prop(__nsh_hv86, "style", {
					...mRow,
					gap: 12,
					width: "100%",
					maxWidth: 520
				});
				insert(__nsh_hv86, () => f.actions.map((control, index) => mAction(id + "-action-" + index, control, void 0, true, index === 0)));
				return __nsh_hv86;
			})() : null,
			() => compact ? mBody(f.plot) : null,
			() => f.seasons.length || f.previousSeason || f.nextSeason ? (() => {
				const __nsh_hv87 = element("view");
				prop(__nsh_hv87, "style", {
					gap: 12,
					borderTopWidth: 1,
					borderColor: mLine,
					paddingTop: 18
				});
				const __nsh_hv88 = element("scroll");
				prop(__nsh_hv88, "horizontal", true);
				prop(__nsh_hv88, "contentStyle", strip);
				insert(__nsh_hv88, () => f.seasons.map((season, index) => mAction(id + "-season-" + index, season)));
				append(__nsh_hv87, __nsh_hv88);
				insert(__nsh_hv87, [() => mShelf("Seasons"), () => mPager(id + "-season", f.previousSeason, f.nextSeason)], __nsh_hv88);
				return __nsh_hv87;
			})() : null,
			() => f.episodes.length || f.previousPage || f.nextPage ? (() => {
				const __nsh_hv89 = element("view");
				prop(__nsh_hv89, "style", { gap: 8 });
				insert(__nsh_hv89, [
					() => f.kind === "shows" ? mShelf("Episodes") : null,
					() => mPager(id, f.previousPage, f.nextPage),
					() => f.episodes.length ? (() => {
						const __nsh_hv90 = element("scroll");
						prop(__nsh_hv90, "horizontal", true);
						prop(__nsh_hv90, "contentStyle", strip);
						insert(__nsh_hv90, () => f.episodes.map((episode, index) => mEpisode(id + "-episode-" + index, episode, index, episodeWidth)));
						return __nsh_hv90;
					})() : null
				]);
				return __nsh_hv89;
			})() : null
		]);
		append(__nsh_hv82, __nsh_hv83);
		append(__nsh_hv82, __nsh_hv84);
		insert(__nsh_hv82, () => mBackdrop(), __nsh_hv83);
		return __nsh_hv82;
	})();
}
const posterGap = 20;
const posterEdge = 32;
const posterCaption = 54;
function mCategoryLabel(f) {
	return f.grid?.categories.find((entry) => entry.selected)?.label || f.category.label;
}
function mPages(f) {
	const id = "uhf-" + f.kind;
	if (f.tabs.some((tab) => tab.focused)) return (() => {
		const __nsh_hv91 = element("view");
		prop(__nsh_hv91, "style", mRow);
		insert(__nsh_hv91, () => f.tabs.map((tab, index) => mAction(id + "-tab-" + index, tab)));
		return __nsh_hv91;
	})();
	return (() => {
		const __nsh_hv92 = element("view");
		prop(__nsh_hv92, "style", {
			flexDirection: "row",
			alignItems: "center",
			gap: 4
		});
		insert(__nsh_hv92, () => f.tabs.map((tab, index) => tab.id ? (() => {
			const __nsh_hv93 = element("view");
			prop(__nsh_hv93, "testID", id + "-tab-" + index);
			prop(__nsh_hv93, "accessible", true);
			prop(__nsh_hv93, "role", "button");
			bindProp(__nsh_hv93, "accessibilityLabel", () => tab.label);
			bindProp(__nsh_hv93, "accessibilityState", () => ({
				selected: tab.selected,
				disabled: !tab.run
			}));
			bindProp(__nsh_hv93, "onPress", () => tab.selected ? void 0 : tab.run);
			bindProp(__nsh_hv93, "hoverStyle", () => tab.selected ? void 0 : { opacity: .76 });
			prop(__nsh_hv93, "style", {
				minHeight: 44,
				paddingHorizontal: 8,
				justifyContent: "center"
			});
			const __nsh_hv94 = element("text");
			bindProp(__nsh_hv94, "style", () => ({
				color: tab.selected ? mText : "#8A868A",
				fontSize: 26,
				fontWeight: "700"
			}));
			insert(__nsh_hv94, () => tab.label);
			append(__nsh_hv93, __nsh_hv94);
			return __nsh_hv93;
		})() : null));
		return __nsh_hv92;
	})();
}
function mTitleCell(read, place, offer, width, poster) {
	const title = computed(() => read().grid?.at(place()));
	const focused = computed(() => !!title()?.focused);
	const watched = computed(() => {
		const t = title();
		return t ? mPercent(t.completed, t.positionSecs, t.durationSecs) : 0;
	});
	return (() => {
		const __nsh_hv95 = element("view");
		bindProp(__nsh_hv95, "style", () => ({
			width: width(),
			height: Math.round(width() * 1.5) + posterCaption
		}));
		const __nsh_hv96 = element("view");
		bindProp(__nsh_hv96, "testID", () => focused() ? "uhf-title-focus" : void 0);
		bindProp(__nsh_hv96, "style", () => ({
			width: width(),
			height: Math.round(width() * 1.5),
			borderRadius: 14,
			overflow: "hidden",
			backgroundColor: "#1D1C22"
		}));
		const __nsh_hv97 = element("view");
		prop(__nsh_hv97, "accessibilityElementsHidden", true);
		prop(__nsh_hv97, "style", {
			...mFill,
			alignItems: "center",
			justifyContent: "center",
			padding: 14
		});
		const __nsh_hv98 = element("text");
		prop(__nsh_hv98, "style", {
			color: "#8F8B92",
			fontSize: 16,
			fontWeight: "600",
			textAlign: "center",
			numberOfLines: 4,
			textOverflow: "ellipsis"
		});
		insert(__nsh_hv98, () => title()?.title ?? "");
		append(__nsh_hv97, __nsh_hv98);
		const __nsh_hv99 = element("view");
		prop(__nsh_hv99, "accessibilityElementsHidden", true);
		prop(__nsh_hv99, "style", {
			...mFill,
			pointerEvents: "none"
		});
		insert(__nsh_hv99, poster);
		const __nsh_hv100 = element("view");
		prop(__nsh_hv100, "accessibilityElementsHidden", true);
		bindProp(__nsh_hv100, "style", () => ({
			position: "absolute",
			left: 0,
			right: 0,
			bottom: 0,
			height: watched() ? 5 : 0,
			backgroundColor: "#00000099",
			pointerEvents: "none"
		}));
		const __nsh_hv101 = element("view");
		bindProp(__nsh_hv101, "style", () => ({
			height: 5,
			width: `${watched()}%`,
			backgroundColor: "#F03255"
		}));
		append(__nsh_hv100, __nsh_hv101);
		const __nsh_hv102 = element("view");
		bindProp(__nsh_hv102, "style", () => ({
			...mFill,
			borderRadius: 14,
			borderWidth: focused() ? 4 : 0,
			borderColor: mText,
			pointerEvents: "none"
		}));
		append(__nsh_hv96, __nsh_hv97);
		append(__nsh_hv96, __nsh_hv99);
		append(__nsh_hv96, __nsh_hv100);
		append(__nsh_hv96, __nsh_hv102);
		const __nsh_hv103 = element("view");
		prop(__nsh_hv103, "accessibilityElementsHidden", true);
		prop(__nsh_hv103, "style", {
			height: posterCaption,
			paddingTop: 8,
			paddingHorizontal: 2,
			gap: 2
		});
		const __nsh_hv104 = element("text");
		bindProp(__nsh_hv104, "style", () => ({
			color: focused() ? mText : mSoft,
			fontSize: 15,
			fontWeight: "600",
			numberOfLines: 1,
			textOverflow: "ellipsis"
		}));
		insert(__nsh_hv104, () => title()?.title ?? "");
		const __nsh_hv105 = element("text");
		prop(__nsh_hv105, "style", {
			color: mDim,
			fontSize: 13,
			numberOfLines: 1,
			textOverflow: "ellipsis"
		});
		insert(__nsh_hv105, () => gJoin([title()?.note ?? "", watched() === 100 ? mWatched(100) : ""]));
		append(__nsh_hv103, __nsh_hv104);
		append(__nsh_hv103, __nsh_hv105);
		append(__nsh_hv95, __nsh_hv96);
		append(__nsh_hv95, __nsh_hv103);
		insert(__nsh_hv95, each(() => [offer()], () => {
			const t = untracked(title);
			if (!t) return null;
			return (() => {
				const __nsh_hv106 = element("view");
				bindProp(__nsh_hv106, "testID", () => "uhf-title-" + untracked(place));
				prop(__nsh_hv106, "accessible", true);
				prop(__nsh_hv106, "role", "button");
				bindProp(__nsh_hv106, "accessibilityLabel", () => gJoin([
					t.title,
					t.note,
					mWatched(untracked(watched))
				], ", "));
				bindProp(__nsh_hv106, "accessibilityState", () => ({
					selected: t.focused,
					disabled: !t.select
				}));
				bindProp(__nsh_hv106, "onPress", () => t.select);
				bindProp(__nsh_hv106, "hoverStyle", () => t.select ? { backgroundColor: "#FFFFFF1F" } : void 0);
				prop(__nsh_hv106, "style", {
					position: "absolute",
					top: 0,
					left: 0,
					right: 0,
					bottom: posterCaption,
					borderRadius: 14
				});
				return __nsh_hv106;
			})();
		}, (o) => o));
		return __nsh_hv95;
	})();
}
function mCategories(read, close, left) {
	const count = computed(() => read().grid?.categories.length ?? 0);
	const at = (place) => read().grid?.categories[place];
	const selected = computed(() => read().grid?.categories.findIndex((entry) => entry.selected) ?? -1);
	let list$1 = null;
	effect(() => {
		const place = selected();
		if (place >= 0) list$1?.scrollToIndex({
			index: place,
			viewPosition: .5,
			animated: false
		});
	});
	return (() => {
		const __nsh_hv107 = element("view");
		prop(__nsh_hv107, "style", mFill);
		const __nsh_hv108 = element("view");
		prop(__nsh_hv108, "testID", "uhf-categories-away");
		prop(__nsh_hv108, "onPress", close);
		prop(__nsh_hv108, "style", {
			...mFill,
			backgroundColor: "#00000099"
		});
		const __nsh_hv109 = element("view");
		prop(__nsh_hv109, "testID", "uhf-categories");
		bindProp(__nsh_hv109, "style", () => ({
			position: "absolute",
			left: Math.max(12, Math.min(left, windowSize().width - 352)),
			top: 4,
			width: 340,
			height: Math.min(windowSize().height - 110, count() * 46 + 16),
			borderRadius: 20,
			borderWidth: 1,
			borderColor: mLine,
			backgroundColor: "#1B1A1F",
			overflow: "hidden",
			padding: 8
		}));
		insert(__nsh_hv109, component(list, {
			ref: (node) => {
				list$1 = node;
			},
			get each() {
				return Array.from({ length: count() }, (_, place) => place);
			},
			keyExtractor: (place) => String(place),
			estimatedItemSize: 46,
			get initialScrollIndex() {
				return Math.max(0, untracked(selected) - 4);
			},
			style: { flex: 1 },
			get children() {
				return (place) => {
					const on = computed(() => selected() === place());
					return (() => {
						const __nsh_hv110 = element("view");
						bindProp(__nsh_hv110, "testID", () => "uhf-category-" + place());
						prop(__nsh_hv110, "accessible", true);
						prop(__nsh_hv110, "role", "button");
						bindProp(__nsh_hv110, "accessibilityLabel", () => at(place())?.label ?? "");
						bindProp(__nsh_hv110, "accessibilityState", () => ({ selected: on() }));
						prop(__nsh_hv110, "onPress", () => {
							at(place())?.run?.();
							close();
						});
						bindProp(__nsh_hv110, "hoverStyle", () => ({ backgroundColor: on() ? mText : "#FFFFFF1A" }));
						bindProp(__nsh_hv110, "style", () => ({
							height: 46,
							borderRadius: 13,
							paddingHorizontal: 14,
							justifyContent: "center",
							backgroundColor: on() ? mText : "transparent"
						}));
						const __nsh_hv111 = element("text");
						bindProp(__nsh_hv111, "style", () => ({
							color: on() ? mInk : mText,
							fontSize: 16,
							fontWeight: on() ? "700" : "500",
							numberOfLines: 1,
							textOverflow: "ellipsis"
						}));
						insert(__nsh_hv111, () => at(place())?.label ?? "");
						append(__nsh_hv110, __nsh_hv111);
						return __nsh_hv110;
					})();
				};
			}
		}));
		append(__nsh_hv107, __nsh_hv108);
		append(__nsh_hv107, __nsh_hv109);
		return __nsh_hv107;
	})();
}
function mPosters(read) {
	const id = "uhf-" + untracked(read).kind;
	const grid = () => read().grid;
	const columns = computed(() => Math.max(1, grid()?.columns ?? 1));
	const count = computed(() => grid()?.count ?? 0);
	const width = computed(() => Math.floor((windowSize().width - 64 - (columns() - 1) * posterGap) / columns()));
	const pitch = computed(() => Math.round(width() * 1.5) + posterCaption + 14);
	const rows = computed(() => Array.from({ length: Math.ceil(count() / columns()) }, (_, row) => row));
	const poster = untracked(() => grid().poster);
	let serial = 0;
	const offer = computed(() => {
		read();
		return ++serial;
	});
	const height = signal(0);
	const top = signal(0);
	const picking = signal(false);
	const opens = signal(24);
	let list$2 = null;
	let asked = "";
	effect(() => {
		const g = grid();
		if (!g || !height() || !g.count) return;
		const across = columns(), from = Math.max(0, Math.floor(top() / pitch()) - 1) * across;
		const to = Math.ceil((top() + height()) / pitch() + 1) * across;
		const held = (place) => place >= g.count || !!g.at(place);
		const more = read().hasMore && to + across >= g.count && !read().loading;
		if (held(from) && held(Math.min(to, g.count - 1)) && !more) return;
		const want = Math.max(0, from - 2 * across), ask = want + "/" + g.count + "/" + across;
		if (ask === asked) return;
		asked = ask;
		untracked(() => g.show(want));
	});
	const shown = computed(() => [
		mCategoryLabel(read()),
		read().source.label,
		read().tools.map((tool) => tool.label).join()
	].join("/"));
	let seen = untracked(() => ({
		list: shown(),
		focus: grid()?.focus,
		across: columns()
	}));
	effect(() => {
		const now = {
			list: shown(),
			focus: grid()?.focus,
			across: columns()
		}, room = height();
		if (!room) return;
		const last = seen;
		seen = now;
		if (now.list !== last.list) {
			list$2?.scrollToOffset({
				offset: 0,
				animated: false
			});
			return;
		}
		if (now.focus === void 0 || now.focus === last.focus && now.across === last.across) return;
		const row = Math.floor(now.focus / now.across), start = row * pitch(), at = untracked(top);
		if (start < at) list$2?.scrollToIndex({
			index: row,
			animated: false
		});
		else if (start + pitch() > at + room) list$2?.scrollToIndex({
			index: row,
			viewPosition: 1,
			animated: false
		});
	});
	let chosen = false;
	let walked = untracked(() => ({
		on: read().category.focused,
		label: mCategoryLabel(read())
	}));
	effect(() => {
		const now = {
			on: read().category.focused,
			label: mCategoryLabel(read())
		}, last = walked;
		walked = now;
		if (!now.on) picking.set(false);
		else if ((!last.on || now.label !== last.label) && !chosen) picking.set(true);
		chosen = false;
	});
	const close = () => {
		chosen = true;
		picking.set(false);
	};
	const first = computed(() => !count());
	return (() => {
		const __nsh_hv112 = element("view");
		prop(__nsh_hv112, "testID", id);
		bindProp(__nsh_hv112, "style", () => ({
			width: windowSize().width,
			height: windowSize().height - (read().searchVisible ? 56 : 0),
			minHeight: 0,
			backgroundColor: "#0B0A0D"
		}));
		const __nsh_hv113 = element("view");
		prop(__nsh_hv113, "style", {
			...mRow,
			paddingLeft: backLeft,
			paddingRight: 24,
			paddingTop: backTop,
			paddingBottom: 12,
			gap: 12
		});
		const __nsh_hv114 = element("view");
		prop(__nsh_hv114, "style", {
			width: 1,
			height: 24,
			backgroundColor: mLine
		});
		const __nsh_hv115 = element("view");
		prop(__nsh_hv115, "onLayout", (e) => opens.set(e.bounds.origin.x));
		insert(__nsh_hv115, () => mPill({
			id: id + "-category",
			label: mCategoryLabel(read()) + "  ▾",
			name: mCategoryLabel(read()),
			focused: read().category.focused,
			selected: picking(),
			run: read().category.run && (() => {
				const f = untracked(read);
				if (untracked(picking)) return close();
				f.category.run?.();
				picking.set(true);
			})
		}));
		const __nsh_hv116 = element("view");
		prop(__nsh_hv116, "style", { flex: 1 });
		append(__nsh_hv113, __nsh_hv114);
		append(__nsh_hv113, __nsh_hv115);
		append(__nsh_hv113, __nsh_hv116);
		insert(__nsh_hv113, [() => backChevron(id + "-close", read().close.run), () => mPages(read())], __nsh_hv114);
		insert(__nsh_hv113, () => mAction(id + "-source", read().source, "Source"), __nsh_hv116);
		insert(__nsh_hv113, [() => read().retry.run ? mAction(id + "-retry", read().retry, "Retry") : null, () => (() => {
			const __nsh_hv117 = element("view");
			prop(__nsh_hv117, "style", mRow);
			insert(__nsh_hv117, () => read().tools.map((tool, index) => mAction(id + "-tool-" + index, tool)));
			return __nsh_hv117;
		})()]);
		const __nsh_hv118 = element("view");
		prop(__nsh_hv118, "style", {
			flex: 1,
			minHeight: 0
		});
		const __nsh_hv119 = element("view");
		prop(__nsh_hv119, "onLayout", (e) => height.set(e.bounds.size.height));
		prop(__nsh_hv119, "style", {
			flex: 1,
			minHeight: 0
		});
		insert(__nsh_hv119, component(list, {
			testID: "uhf-posters",
			ref: (node) => {
				list$2 = node;
			},
			get each() {
				return rows();
			},
			keyExtractor: (row) => String(row),
			get estimatedItemSize() {
				return pitch();
			},
			contentStyle: {
				paddingHorizontal: posterEdge,
				paddingTop: 6,
				paddingBottom: 24
			},
			onScroll: (e) => top.set(Math.max(0, e.offset.y)),
			style: { flex: 1 },
			get children() {
				return (row) => (() => {
					const __nsh_hv120 = element("view");
					bindProp(__nsh_hv120, "style", () => ({
						height: pitch(),
						flexDirection: "row",
						gap: posterGap
					}));
					insert(__nsh_hv120, each(() => Array.from({ length: columns() }, (_, column) => column), (item) => {
						const place = computed(() => row() * columns() + item());
						return mTitleCell(read, place, () => offer() + "/" + place(), width, poster(place, () => grid()?.at(place())?.poster ?? 0));
					}, (column) => column));
					return __nsh_hv120;
				})();
			}
		}));
		append(__nsh_hv118, __nsh_hv119);
		insert(__nsh_hv118, [() => first() ? (() => {
			const __nsh_hv121 = element("view");
			prop(__nsh_hv121, "style", {
				...mFill,
				alignItems: "center",
				justifyContent: "center",
				gap: 16,
				padding: 32
			});
			insert(__nsh_hv121, [() => mNote(read().emptyText || read().status || (read().loading ? "Loading titles…" : "No titles in this view")), () => mAction(id + "-empty-action", read().emptyAction)]);
			return __nsh_hv121;
		})() : null, () => picking() && grid() ? mCategories(read, close, untracked(opens)) : null]);
		append(__nsh_hv112, __nsh_hv113);
		append(__nsh_hv112, __nsh_hv118);
		return __nsh_hv112;
	})();
}
const mWide = platform.idiom === "desktop";
/** The app then offers every title with its poster to the pages below. */
const mediaGrid = mWide ? "posters" : void 0;
const mountedMedia = (read) => {
	const browse = () => read();
	const scrolls = computed(() => {
		const f = read();
		return f.page === "browse" && !!f.grid;
	});
	return (() => {
		const __nsh_hv122 = element("view");
		prop(__nsh_hv122, "style", {
			width: "100%",
			height: "100%",
			minHeight: 0
		});
		insert(__nsh_hv122, () => scrolls() ? untracked(() => mPosters(browse)) : renderMedia(read()));
		return __nsh_hv122;
	})();
};
const mountedViews = mWide ? {
	movies: mountedMedia,
	shows: mountedMedia
} : {};
function renderMedia(f) {
	return f.page === "detail" ? mDetail(f) : mBrowse(f);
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
const rJewels = [
	"#1B7F6E",
	"#2B63D9",
	"#D96B27",
	"#26A65B",
	"#8A4FD3",
	"#C83E4D"
];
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
		const __nsh_hv123 = element("view");
		prop(__nsh_hv123, "testID", id);
		prop(__nsh_hv123, "accessible", true);
		prop(__nsh_hv123, "role", "button");
		prop(__nsh_hv123, "accessibilityLabel", accessibleName ?? label);
		prop(__nsh_hv123, "accessibilityState", {
			disabled: !run,
			selected: !!selected
		});
		prop(__nsh_hv123, "onPress", run);
		prop(__nsh_hv123, "hoverStyle", run ? { opacity: .84 } : void 0);
		((__nsh_ho, __nsh_hk) => ref(__nsh_ho[__nsh_hk], __nsh_hv123) || (__nsh_ho[__nsh_hk] = __nsh_hv123))(reveal, "ref");
		bindProp(__nsh_hv123, "onLayout", () => reveal.onLayout);
		prop(__nsh_hv123, "style", {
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
		const __nsh_hv124 = element("text");
		prop(__nsh_hv124, "style", {
			color: ink,
			fontSize: compact ? 14 : 16,
			fontWeight: active || selected || destructive ? "700" : "600",
			numberOfLines: 1,
			textOverflow: "ellipsis"
		});
		insert(__nsh_hv124, destructive ? "! " + label : label);
		append(__nsh_hv123, __nsh_hv124);
		return __nsh_hv123;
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
		const __nsh_hv125 = element("view");
		bindProp(__nsh_hv125, "style", () => ({
			backgroundColor: rColors.card,
			borderWidth: 1,
			borderColor: rColors.border,
			borderRadius: 20,
			padding: compact ? 12 : 20,
			gap: 14
		}));
		insert(__nsh_hv125, [() => f.focusedTitle || f.focusedStatus ? (() => {
			const __nsh_hv126 = element("view");
			prop(__nsh_hv126, "style", { gap: 4 });
			insert(__nsh_hv126, [() => f.focusedTitle ? (() => {
				const __nsh_hv127 = element("text");
				prop(__nsh_hv127, "accessible", true);
				prop(__nsh_hv127, "role", "header");
				bindProp(__nsh_hv127, "style", () => ({
					color: rColors.text,
					fontSize: compact ? 19 : 24,
					fontWeight: "800",
					numberOfLines: 2
				}));
				insert(__nsh_hv127, () => f.focusedTitle);
				return __nsh_hv127;
			})() : null, () => f.focusedStatus ? (() => {
				const __nsh_hv128 = element("text");
				bindProp(__nsh_hv128, "style", () => ({
					color: rColors.secondary,
					fontSize: 15
				}));
				insert(__nsh_hv128, () => f.focusedStatus);
				return __nsh_hv128;
			})() : null]);
			return __nsh_hv126;
		})() : null, () => f.actions.length ? (() => {
			const __nsh_hv129 = element("view");
			prop(__nsh_hv129, "style", {
				flexDirection: "row",
				flexWrap: "wrap",
				gap: 10
			});
			insert(__nsh_hv129, () => f.actions.map((action, index) => rControl(id + "-action-" + index, action)));
			return __nsh_hv129;
		})() : null]);
		return __nsh_hv125;
	})() : null;
	const sidePanel = !!panel && width >= 1080;
	const inlineIndex = panel && !sidePanel ? f.items.findIndex((item) => item.focused && (!f.focusedTitle || item.title === f.focusedTitle)) : -1;
	const range = f.items.length ? `${f.offset + 1}–${f.offset + f.items.length}` : "";
	const countSummary = [range && f.total > 0 ? `${range} of ${f.total}` : range, f.active ? `${f.active} recording` : ""].filter(Boolean).join(" · ");
	return (() => {
		const __nsh_hv130 = element("view");
		bindProp(__nsh_hv130, "testID", () => "uhf-" + f.kind);
		bindProp(__nsh_hv130, "style", () => ({
			height,
			flexShrink: 0,
			backgroundColor: rColors.bg
		}));
		const __nsh_hv131 = element("view");
		bindProp(__nsh_hv131, "style", () => ({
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
		const __nsh_hv132 = element("view");
		prop(__nsh_hv132, "style", {
			flexGrow: 1,
			flexBasis: compact ? 120 : 200,
			minWidth: 0,
			gap: 3
		});
		const __nsh_hv133 = element("text");
		prop(__nsh_hv133, "accessible", true);
		prop(__nsh_hv133, "role", "header");
		bindProp(__nsh_hv133, "style", () => ({
			color: rColors.text,
			fontSize: compact ? 23 : 34,
			fontWeight: "800",
			numberOfLines: 1
		}));
		insert(__nsh_hv133, () => f.title || "Recordings");
		append(__nsh_hv132, __nsh_hv133);
		insert(__nsh_hv132, () => countSummary ? (() => {
			const __nsh_hv134 = element("text");
			bindProp(__nsh_hv134, "style", () => ({
				color: rColors.secondary,
				fontSize: 15,
				fontWeight: "500",
				numberOfLines: 1
			}));
			insert(__nsh_hv134, countSummary);
			return __nsh_hv134;
		})() : null);
		append(__nsh_hv131, __nsh_hv132);
		insert(__nsh_hv131, () => backChevron(id + "-close", f.close.run), __nsh_hv132);
		insert(__nsh_hv131, () => f.previousPage || f.nextPage || f.returnToPlayer ? (() => {
			const __nsh_hv135 = element("view");
			prop(__nsh_hv135, "style", {
				width: compact ? "100%" : void 0,
				maxWidth: "100%",
				flexDirection: "row",
				flexWrap: "wrap",
				alignItems: "center",
				gap: 8
			});
			insert(__nsh_hv135, [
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
			return __nsh_hv135;
		})() : null);
		const __nsh_hv136 = element("view");
		prop(__nsh_hv136, "style", {
			flex: 1,
			minHeight: 0,
			flexDirection: "row"
		});
		const __nsh_hv137 = element("scroll");
		prop(__nsh_hv137, "style", {
			flex: 1,
			minWidth: 0,
			minHeight: 0
		});
		prop(__nsh_hv137, "contentStyle", {
			paddingHorizontal: gutter,
			paddingVertical: compact ? 10 : 20,
			gap: 16
		});
		const __nsh_hv149 = element("view");
		prop(__nsh_hv149, "style", { gap: 10 });
		insert(__nsh_hv149, () => f.items.map((item, index) => {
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
				const __nsh_hv150 = element("view");
				prop(__nsh_hv150, "ref", inline ? void 0 : reveal.ref);
				bindProp(__nsh_hv150, "onLayout", () => inline ? void 0 : reveal.onLayout);
				bindProp(__nsh_hv150, "style", () => ({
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
				const __nsh_hv151 = element("view");
				prop(__nsh_hv151, "testID", itemId);
				prop(__nsh_hv151, "accessible", true);
				bindProp(__nsh_hv151, "role", () => item.select ? "button" : void 0);
				bindProp(__nsh_hv151, "accessibilityLabel", () => context ? item.title + ", " + context : item.title);
				bindProp(__nsh_hv151, "onPress", () => item.select);
				bindProp(__nsh_hv151, "hoverStyle", () => item.select ? { opacity: .84 } : void 0);
				prop(__nsh_hv151, "style", {
					flex: 1,
					minWidth: 0,
					minHeight: 56,
					flexDirection: "row",
					alignItems: "center",
					gap: compact ? 8 : 16
				});
				const __nsh_hv152 = element("view");
				prop(__nsh_hv152, "style", {
					width: compact ? 42 : 64,
					height: 46,
					borderRadius: 11,
					backgroundColor: tileBg,
					justifyContent: "center",
					alignItems: "center",
					flexShrink: 0
				});
				const __nsh_hv153 = element("text");
				prop(__nsh_hv153, "style", {
					color: "#FFFFFF",
					fontSize: 16,
					fontWeight: "800",
					numberOfLines: 1
				});
				insert(__nsh_hv153, initials);
				append(__nsh_hv152, __nsh_hv153);
				const __nsh_hv154 = element("view");
				prop(__nsh_hv154, "style", {
					flex: 1,
					minWidth: 0,
					gap: 4
				});
				const __nsh_hv155 = element("view");
				prop(__nsh_hv155, "style", {
					flexDirection: compact ? "column" : "row",
					alignItems: compact ? "flex-start" : "center",
					gap: compact ? 4 : 10
				});
				const __nsh_hv156 = element("text");
				bindProp(__nsh_hv156, "style", () => ({
					flex: compact ? void 0 : 1,
					minWidth: 0,
					maxWidth: "100%",
					color: item.focused ? rColors.cardFocusedText : rColors.text,
					fontSize: compact ? 17 : 19,
					fontWeight: "700",
					numberOfLines: compact ? 2 : 1,
					textOverflow: "ellipsis"
				}));
				insert(__nsh_hv156, () => item.title);
				append(__nsh_hv155, __nsh_hv156);
				insert(__nsh_hv155, () => item.statusLabel ? (() => {
					const __nsh_hv157 = element("view");
					bindProp(__nsh_hv157, "style", () => ({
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
					const __nsh_hv159 = element("text");
					bindProp(__nsh_hv159, "style", () => ({
						color: tone.ink,
						flexShrink: 1,
						textOverflow: "ellipsis",
						fontSize: 12,
						fontWeight: "700",
						numberOfLines: 1
					}));
					insert(__nsh_hv159, () => item.statusLabel);
					append(__nsh_hv157, __nsh_hv159);
					insert(__nsh_hv157, () => tone.dot ? (() => {
						const __nsh_hv158 = element("view");
						bindProp(__nsh_hv158, "style", () => ({
							width: 7,
							height: 7,
							borderRadius: 999,
							backgroundColor: tone.dot
						}));
						return __nsh_hv158;
					})() : null, __nsh_hv159);
					return __nsh_hv157;
				})() : null);
				append(__nsh_hv154, __nsh_hv155);
				insert(__nsh_hv154, [() => subtitle ? (() => {
					const __nsh_hv160 = element("text");
					bindProp(__nsh_hv160, "style", () => ({
						color: item.focused ? rColors.cardFocusedSub : rColors.secondary,
						fontSize: 14,
						fontWeight: "500",
						numberOfLines: 1
					}));
					insert(__nsh_hv160, subtitle);
					return __nsh_hv160;
				})() : null, () => item.reason ? (() => {
					const __nsh_hv161 = element("text");
					bindProp(__nsh_hv161, "style", () => ({
						color: item.focused ? rColors.cardFocusedSub : rColors.muted,
						fontSize: 13,
						numberOfLines: 1
					}));
					insert(__nsh_hv161, () => item.reason);
					return __nsh_hv161;
				})() : null]);
				append(__nsh_hv151, __nsh_hv152);
				append(__nsh_hv151, __nsh_hv154);
				append(__nsh_hv150, __nsh_hv151);
				insert(__nsh_hv150, () => item.options ? rPill({
					id: itemId + "-options",
					label: compact ? "•••" : "Options",
					accessibleName: "Options for " + item.title,
					run: item.options,
					compact: true,
					onLight: item.focused
				}) : null);
				return __nsh_hv150;
			})();
			return inline ? (() => {
				const __nsh_hv162 = element("view");
				((__nsh_ho, __nsh_hk) => ref(__nsh_ho[__nsh_hk], __nsh_hv162) || (__nsh_ho[__nsh_hk] = __nsh_hv162))(reveal, "ref");
				bindProp(__nsh_hv162, "onLayout", () => reveal.onLayout);
				prop(__nsh_hv162, "style", { gap: 6 });
				insert(__nsh_hv162, [row, panel]);
				return __nsh_hv162;
			})() : row;
		}));
		append(__nsh_hv137, __nsh_hv149);
		insert(__nsh_hv137, [
			() => f.error ? (() => {
				const __nsh_hv138 = element("view");
				bindProp(__nsh_hv138, "style", () => ({
					backgroundColor: rColors.errorBg,
					borderWidth: 1,
					borderColor: rColors.errorBorder,
					borderRadius: 16,
					paddingHorizontal: 18,
					paddingVertical: 14
				}));
				const __nsh_hv139 = element("text");
				bindProp(__nsh_hv139, "style", () => ({
					color: rColors.errorText,
					fontSize: 15,
					fontWeight: "600"
				}));
				insert(__nsh_hv139, () => f.error);
				append(__nsh_hv138, __nsh_hv139);
				return __nsh_hv138;
			})() : null,
			() => f.status || f.requirements ? (() => {
				const __nsh_hv140 = element("view");
				bindProp(__nsh_hv140, "style", () => ({
					backgroundColor: rColors.surface,
					borderWidth: 1,
					borderColor: rColors.borderSubtle,
					borderRadius: 16,
					paddingHorizontal: 18,
					paddingVertical: 14,
					gap: 4
				}));
				insert(__nsh_hv140, [() => f.status ? (() => {
					const __nsh_hv141 = element("text");
					bindProp(__nsh_hv141, "style", () => ({
						color: rColors.text,
						fontSize: 15,
						fontWeight: "600"
					}));
					insert(__nsh_hv141, () => f.status);
					return __nsh_hv141;
				})() : null, () => f.requirements ? (() => {
					const __nsh_hv142 = element("text");
					bindProp(__nsh_hv142, "style", () => ({
						color: rColors.secondary,
						fontSize: 14
					}));
					insert(__nsh_hv142, () => f.requirements);
					return __nsh_hv142;
				})() : null]);
				return __nsh_hv140;
			})() : null,
			() => f.notice ? (() => {
				const __nsh_hv143 = element("view");
				bindProp(__nsh_hv143, "style", () => ({
					flexDirection: "row",
					gap: 14,
					backgroundColor: rColors.noticeBg,
					borderWidth: 1,
					borderColor: rColors.border,
					borderRadius: 18,
					padding: 18
				}));
				const __nsh_hv144 = element("view");
				bindProp(__nsh_hv144, "style", () => ({
					width: 4,
					borderRadius: 999,
					backgroundColor: rColors.noticeAccent
				}));
				const __nsh_hv145 = element("view");
				prop(__nsh_hv145, "style", {
					flex: 1,
					minWidth: 0,
					gap: 6
				});
				const __nsh_hv146 = element("text");
				prop(__nsh_hv146, "accessible", true);
				prop(__nsh_hv146, "role", "header");
				bindProp(__nsh_hv146, "style", () => ({
					color: rColors.text,
					fontSize: 20,
					fontWeight: "700"
				}));
				insert(__nsh_hv146, () => f.notice.title);
				append(__nsh_hv145, __nsh_hv146);
				insert(__nsh_hv145, [() => f.notice.description ? (() => {
					const __nsh_hv147 = element("text");
					bindProp(__nsh_hv147, "style", () => ({
						color: rColors.secondary,
						fontSize: 15
					}));
					insert(__nsh_hv147, () => f.notice.description);
					return __nsh_hv147;
				})() : null, () => f.notice.lines.map((line) => line ? (() => {
					const __nsh_hv148 = element("text");
					bindProp(__nsh_hv148, "style", () => ({
						color: rColors.text,
						fontSize: 14
					}));
					insert(__nsh_hv148, line);
					return __nsh_hv148;
				})() : null)]);
				append(__nsh_hv143, __nsh_hv144);
				append(__nsh_hv143, __nsh_hv145);
				return __nsh_hv143;
			})() : null,
			!sidePanel && inlineIndex < 0 ? panel : null
		], __nsh_hv149);
		insert(__nsh_hv137, () => !f.items.length ? (() => {
			const __nsh_hv163 = element("view");
			bindProp(__nsh_hv163, "style", () => ({
				backgroundColor: rColors.surface,
				borderWidth: 1,
				borderColor: rColors.borderSubtle,
				borderRadius: 20,
				padding: 36,
				alignItems: "center",
				justifyContent: "center"
			}));
			const __nsh_hv164 = element("text");
			bindProp(__nsh_hv164, "style", () => ({
				color: rColors.secondary,
				fontSize: 17,
				fontWeight: "500"
			}));
			insert(__nsh_hv164, () => f.emptyMessage || "No recordings in this view");
			append(__nsh_hv163, __nsh_hv164);
			return __nsh_hv163;
		})() : null);
		append(__nsh_hv136, __nsh_hv137);
		insert(__nsh_hv136, () => sidePanel ? (() => {
			const __nsh_hv165 = element("scroll");
			prop(__nsh_hv165, "style", {
				width: 340,
				flexShrink: 0,
				minHeight: 0
			});
			prop(__nsh_hv165, "contentStyle", {
				paddingVertical: 20,
				paddingRight: gutter
			});
			insert(__nsh_hv165, panel);
			return __nsh_hv165;
		})() : null);
		append(__nsh_hv130, __nsh_hv131);
		append(__nsh_hv130, __nsh_hv136);
		return __nsh_hv130;
	})();
}
const popupPanel = "#1B1A1F";
const popupLook = {
	panel: popupPanel,
	text: gText,
	muted: gMuted,
	button: "#2C2B31",
	focus: gText,
	focusText: gInk,
	accent: gText,
	radius: 14
};
const popupCard = {
	borderRadius: 20,
	borderWidth: 1,
	borderColor: mLine,
	backgroundColor: popupPanel,
	overflow: "hidden"
};
const popupRow = 48;
let groupsAt = {
	left: 22,
	top: 70
};
function popupGroups(read) {
	const count = computed(() => read().entries.length);
	const at = (place) => read().entries[place];
	const place = untracked(() => read().overPlayer) ? {
		left: 22,
		top: 22
	} : groupsAt;
	const width = () => Math.min(380, windowSize().width - 24);
	const top = () => Math.min(place.top, Math.max(12, windowSize().height - 420));
	let list$3 = null;
	effect(() => {
		const index = read().focused;
		if (read().keys) list$3?.scrollToIndex({
			index,
			viewPosition: .5,
			animated: false
		});
	});
	return (() => {
		const __nsh_hv166 = element("view");
		prop(__nsh_hv166, "style", { flex: 1 });
		const __nsh_hv167 = element("view");
		prop(__nsh_hv167, "testID", "uhf-groups-away");
		prop(__nsh_hv167, "accessible", true);
		prop(__nsh_hv167, "role", "button");
		bindProp(__nsh_hv167, "accessibilityLabel", () => read().closeLabel);
		prop(__nsh_hv167, "onPress", () => read().close());
		prop(__nsh_hv167, "style", {
			...mFill,
			backgroundColor: "#00000099"
		});
		const __nsh_hv168 = element("view");
		prop(__nsh_hv168, "testID", "uhf-groups");
		bindProp(__nsh_hv168, "style", () => ({
			...popupCard,
			position: "absolute",
			width: width(),
			top: top(),
			left: Math.max(12, Math.min(place.left, windowSize().width - width() - 12)),
			height: Math.min(windowSize().height - top() - 16, count() * popupRow + 58),
			padding: 8
		}));
		const __nsh_hv169 = element("text");
		prop(__nsh_hv169, "accessible", true);
		prop(__nsh_hv169, "role", "header");
		prop(__nsh_hv169, "style", {
			height: 40,
			lineHeight: 40,
			paddingHorizontal: 12,
			color: gMuted,
			fontSize: 14,
			fontWeight: "600"
		});
		insert(__nsh_hv169, () => read().title);
		append(__nsh_hv168, __nsh_hv169);
		insert(__nsh_hv168, component(list, {
			ref: (node) => {
				list$3 = node;
			},
			get each() {
				return Array.from({ length: count() }, (_, index) => index);
			},
			keyExtractor: (index) => String(index),
			estimatedItemSize: popupRow,
			get initialScrollIndex() {
				return Math.max(0, untracked(() => read().focused) - 3);
			},
			style: { flex: 1 },
			get children() {
				return (index) => {
					const entry = computed(() => at(index()));
					const focused = computed(() => read().keys && read().focused === index());
					const on = computed(() => !!entry()?.selected);
					const ink = () => focused() ? gInk : gText;
					return (() => {
						const __nsh_hv170 = element("view");
						bindProp(__nsh_hv170, "style", () => ({
							height: popupRow,
							flexDirection: "row",
							alignItems: "center",
							borderRadius: 13,
							backgroundColor: focused() ? gText : on() ? "#FFFFFF24" : "transparent"
						}));
						const __nsh_hv171 = element("view");
						bindProp(__nsh_hv171, "testID", () => "uhf-group-" + index());
						prop(__nsh_hv171, "accessible", true);
						prop(__nsh_hv171, "role", "button");
						bindProp(__nsh_hv171, "accessibilityLabel", () => entry()?.name ?? "");
						bindProp(__nsh_hv171, "accessibilityState", () => entry()?.expanded === void 0 ? { selected: on() } : {
							selected: on(),
							expanded: entry().expanded
						});
						prop(__nsh_hv171, "onPress", () => at(index())?.choose());
						prop(__nsh_hv171, "onLongPress", () => at(index())?.more?.());
						prop(__nsh_hv171, "onContextMenu", () => at(index())?.more?.());
						bindProp(__nsh_hv171, "hoverStyle", () => ({ backgroundColor: focused() ? gText : "#FFFFFF1A" }));
						prop(__nsh_hv171, "style", {
							flex: 1,
							minWidth: 0,
							height: popupRow,
							borderRadius: 13,
							paddingHorizontal: 12,
							gap: 10,
							flexDirection: "row",
							alignItems: "center"
						});
						const __nsh_hv173 = element("text");
						bindProp(__nsh_hv173, "style", () => ({
							flex: 1,
							minWidth: 0,
							color: ink(),
							fontSize: 16,
							fontWeight: on() || focused() ? "700" : "500",
							numberOfLines: 1,
							textOverflow: "ellipsis"
						}));
						insert(__nsh_hv173, () => (entry()?.name ?? "").replace(/^[▸▾]\s*/, ""));
						append(__nsh_hv171, __nsh_hv173);
						insert(__nsh_hv171, () => entry()?.expanded === void 0 ? null : (() => {
							const __nsh_hv172 = element("text");
							prop(__nsh_hv172, "accessibilityElementsHidden", true);
							bindProp(__nsh_hv172, "style", () => ({
								width: 14,
								color: focused() ? gInk : gMuted,
								fontSize: 13
							}));
							insert(__nsh_hv172, () => entry()?.expanded ? "▾" : "▸");
							return __nsh_hv172;
						})(), __nsh_hv173);
						append(__nsh_hv170, __nsh_hv171);
						insert(__nsh_hv170, () => entry()?.more ? (() => {
							const __nsh_hv174 = element("view");
							bindProp(__nsh_hv174, "testID", () => "uhf-group-more-" + index());
							prop(__nsh_hv174, "accessible", true);
							prop(__nsh_hv174, "role", "button");
							bindProp(__nsh_hv174, "accessibilityLabel", () => read().moreLabel + " · " + (entry()?.name ?? ""));
							prop(__nsh_hv174, "onPress", () => at(index())?.more?.());
							bindProp(__nsh_hv174, "hoverStyle", () => ({ backgroundColor: focused() ? "#0000001A" : "#FFFFFF1A" }));
							prop(__nsh_hv174, "style", {
								width: 48,
								height: popupRow,
								borderRadius: 13,
								alignItems: "center",
								justifyContent: "center"
							});
							const __nsh_hv175 = element("text");
							prop(__nsh_hv175, "accessibilityElementsHidden", true);
							bindProp(__nsh_hv175, "style", () => ({
								color: focused() ? gInk : gMuted,
								fontSize: 14
							}));
							const __nsh_hv176 = text("•••");
							append(__nsh_hv175, __nsh_hv176);
							append(__nsh_hv174, __nsh_hv175);
							return __nsh_hv174;
						})() : null);
						return __nsh_hv170;
					})();
				};
			}
		}));
		append(__nsh_hv166, __nsh_hv167);
		append(__nsh_hv166, __nsh_hv168);
		return __nsh_hv166;
	})();
}
function popupMenu(menu) {
	return (() => {
		const __nsh_hv177 = element("view");
		prop(__nsh_hv177, "style", {
			flex: 1,
			minHeight: 0,
			justifyContent: "center"
		});
		const __nsh_hv178 = element("view");
		prop(__nsh_hv178, "testID", "uhf-menu-away");
		prop(__nsh_hv178, "accessibilityElementsHidden", true);
		bindProp(__nsh_hv178, "onPress", () => menu.back);
		prop(__nsh_hv178, "style", mFill);
		const __nsh_hv179 = element("view");
		prop(__nsh_hv179, "testID", "uhf-menu");
		prop(__nsh_hv179, "style", {
			...popupCard,
			flexShrink: 1,
			minHeight: 0,
			padding: 8
		});
		const __nsh_hv181 = element("scroll");
		prop(__nsh_hv181, "style", {
			flexShrink: 1,
			minHeight: 0
		});
		insert(__nsh_hv181, () => menu.rows.map((row) => {
			const color = row.focused ? gInk : row.kind !== "item" ? gMuted : row.run ? gText : "#FFFFFF66";
			const item = row.kind === "item";
			return (() => {
				const __nsh_hv182 = element("view");
				spread(__nsh_hv182, gReveal(row.focused));
				prop(__nsh_hv182, "accessible", true);
				bindProp(__nsh_hv182, "role", () => item ? row.checked === void 0 ? "menuitem" : "checkbox" : row.kind === "heading" ? "header" : "text");
				bindProp(__nsh_hv182, "accessibilityLabel", () => gJoin([row.title, row.detail], " · "));
				bindProp(__nsh_hv182, "disabled", () => item && !row.run);
				bindProp(__nsh_hv182, "accessibilityState", () => row.checked === void 0 ? { selected: row.focused } : {
					selected: row.focused,
					checked: row.checked
				});
				bindProp(__nsh_hv182, "onPress", () => row.run);
				bindProp(__nsh_hv182, "onLongPress", () => row.more);
				bindProp(__nsh_hv182, "onContextMenu", () => row.more);
				bindProp(__nsh_hv182, "hoverStyle", () => row.run && !row.focused ? { backgroundColor: "#FFFFFF1A" } : void 0);
				bindProp(__nsh_hv182, "style", () => ({
					minHeight: item ? 46 : 34,
					borderRadius: 13,
					paddingHorizontal: 12,
					paddingVertical: item ? 7 : 5,
					flexDirection: "row",
					alignItems: "center",
					gap: 12,
					backgroundColor: row.focused ? gText : "transparent"
				}));
				const __nsh_hv185 = element("view");
				prop(__nsh_hv185, "style", {
					flex: 1,
					minWidth: 0,
					gap: 2
				});
				const __nsh_hv186 = element("text");
				prop(__nsh_hv186, "style", {
					color,
					fontSize: item ? 16 : 13,
					fontWeight: item ? "500" : "600"
				});
				insert(__nsh_hv186, () => row.title);
				append(__nsh_hv185, __nsh_hv186);
				insert(__nsh_hv185, () => row.detail ? (() => {
					const __nsh_hv187 = element("text");
					bindProp(__nsh_hv187, "style", () => ({
						color: row.focused ? "#333333" : gMuted,
						fontSize: 13
					}));
					insert(__nsh_hv187, () => row.detail);
					return __nsh_hv187;
				})() : null);
				append(__nsh_hv182, __nsh_hv185);
				insert(__nsh_hv182, () => row.checked === void 0 ? null : (() => {
					const __nsh_hv183 = element("view");
					bindProp(__nsh_hv183, "style", () => ({
						width: 20,
						height: 20,
						borderRadius: 6,
						borderWidth: 1.5,
						borderColor: color,
						alignItems: "center",
						justifyContent: "center",
						backgroundColor: row.checked ? color : "transparent"
					}));
					const __nsh_hv184 = element("text");
					bindProp(__nsh_hv184, "style", () => ({
						fontSize: 13,
						fontWeight: "700",
						color: row.focused ? gText : gInk
					}));
					insert(__nsh_hv184, () => row.checked ? "✓" : "");
					append(__nsh_hv183, __nsh_hv184);
					return __nsh_hv183;
				})(), __nsh_hv185);
				return __nsh_hv182;
			})();
		}));
		append(__nsh_hv179, __nsh_hv181);
		insert(__nsh_hv179, () => menu.title ? (() => {
			const __nsh_hv180 = element("text");
			prop(__nsh_hv180, "testID", "menu-title");
			prop(__nsh_hv180, "accessible", true);
			prop(__nsh_hv180, "role", "header");
			prop(__nsh_hv180, "style", {
				color: gText,
				fontSize: 19,
				fontWeight: "700",
				paddingHorizontal: 12,
				paddingVertical: 10,
				flexShrink: 0,
				numberOfLines: 2,
				textOverflow: "ellipsis"
			});
			insert(__nsh_hv180, () => menu.title);
			return __nsh_hv180;
		})() : null, __nsh_hv181);
		append(__nsh_hv177, __nsh_hv178);
		append(__nsh_hv177, __nsh_hv179);
		return __nsh_hv177;
	})();
}
const popups = {
	look: popupLook,
	groups: popupGroups,
	menu: popupMenu
};
const guideLayout = "backdrop";
const guidePreview = "corner";
const guideNavigation = "shelf";
const guideReturn = "direct";
const guideRows = "fill";
function compactTab(id, label, icon, run, focused, selected = false) {
	const reveal = gReveal(focused);
	const color = focused ? gInk : selected ? gLive : gText;
	return (() => {
		const __nsh_hv188 = element("view");
		prop(__nsh_hv188, "testID", id);
		prop(__nsh_hv188, "accessible", true);
		prop(__nsh_hv188, "role", "tab");
		prop(__nsh_hv188, "accessibilityLabel", label);
		prop(__nsh_hv188, "accessibilityState", {
			selected,
			disabled: !run
		});
		prop(__nsh_hv188, "onPress", run);
		((__nsh_ho, __nsh_hk) => ref(__nsh_ho[__nsh_hk], __nsh_hv188) || (__nsh_ho[__nsh_hk] = __nsh_hv188))(reveal, "ref");
		bindProp(__nsh_hv188, "onLayout", () => reveal.onLayout);
		prop(__nsh_hv188, "hoverStyle", run ? { opacity: .8 } : void 0);
		prop(__nsh_hv188, "style", {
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
		const __nsh_hv189 = element("view");
		prop(__nsh_hv189, "testID", focused ? "uhf-nav-focus" : void 0);
		insert(__nsh_hv189, () => gLine(label, 13, color));
		append(__nsh_hv188, __nsh_hv189);
		insert(__nsh_hv188, () => typeof icon === "string" ? gLine(icon, 20, color) : icon, __nsh_hv189);
		return __nsh_hv188;
	})();
}
function routeButton(read, offer, draw) {
	const run = computed(() => {
		const f = read(), offered = offer(f);
		return offered && (f.pageRoute ?? offered);
	});
	return each(() => run() ? [run()] : [], (command) => untracked(() => draw(command(), () => read().keys)), (command) => command);
}
const patinaMark = "data:image/svg+xml,<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 100 100'><rect x='16' y='30' width='68' height='54' rx='11' fill='none' stroke='%23E8EDF0' stroke-width='5'/><g fill='none' stroke='%23E8EDF0' stroke-width='5' stroke-linecap='round'><path d='M28 84L24 92'/><path d='M72 84L76 92'/></g><g fill='none' stroke='%239CCBEB' stroke-width='3.5' stroke-linecap='round'><path d='M50 27L37 10'/><path d='M50 27L65 6'/></g><circle cx='37' cy='10' r='2.8' fill='%239CCBEB'/><circle cx='65' cy='6' r='2.8' fill='%239CCBEB'/><path d='M44.5 27.5A5.5 5.5 0 0 1 55.5 27.5Z' fill='%23E8EDF0'/><g transform='translate(38.15 40.647) scale(0.237)' fill='none' stroke='%23E8EDF0' stroke-width='14'><circle cx='50' cy='50' r='43'/><path d='M7 0V145'/></g><circle cx='75' cy='75' r='3' fill='%239CCBEB'/></svg>";
const atFoot = (item) => !!item.bottom;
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
	const listRef = gReveal(!!f.listFocus);
	const entries = 1 + nav.length + (list ? 1 : 0);
	const head = height < 860 ? 6 : 16;
	const room = height - 36 - 20 - 40 - 2 * head;
	const gap = room / entries >= 49 ? 5 : 2;
	const row = Math.max(44, Math.min(width * .03, room / entries - gap));
	return {
		menu: {
			head,
			gap,
			row,
			text: Math.max(15, Math.min(17, row * .34))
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
		listRef
	};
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
const shelfGap = 16;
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
	const navWidth = () => Math.max(208, Math.min(228, windowSize().width * .155));
	const shelfHeight = cardWidth * .48 + 80;
	const shelfFrame = (cards) => glide ? (() => {
		const __nsh_hv190 = element("view");
		prop(__nsh_hv190, "testID", "uhf-shelf");
		spread(__nsh_hv190, glide.pan);
		spread(__nsh_hv190, panWatch);
		prop(__nsh_hv190, "panActivation", {
			activeOffsetX: 10,
			failOffsetY: 10
		});
		prop(__nsh_hv190, "onLayout", (e) => glide.measure(e.bounds.size.width));
		prop(__nsh_hv190, "style", {
			height: shelfHeight,
			overflow: "hidden"
		});
		const __nsh_hv191 = element("view");
		bindProp(__nsh_hv191, "style", () => ({
			flexDirection: "row",
			gap: shelfGap,
			left: -glide.along()
		}));
		insert(__nsh_hv191, cards);
		append(__nsh_hv190, __nsh_hv191);
		insert(__nsh_hv190, () => glideStopper(glide));
		return __nsh_hv190;
	})() : (() => {
		const __nsh_hv192 = element("view");
		prop(__nsh_hv192, "testID", "uhf-shelf");
		prop(__nsh_hv192, "onWheel", wheel);
		prop(__nsh_hv192, "onLayout", (e) => shelfWidth.set(e.bounds.size.width));
		const __nsh_hv193 = element("scroll");
		prop(__nsh_hv193, "horizontal", true);
		prop(__nsh_hv193, "scrollable", false);
		prop(__nsh_hv193, "ref", (node) => {
			shelf = node;
		});
		prop(__nsh_hv193, "style", { height: shelfHeight });
		bindProp(__nsh_hv193, "contentStyle", () => ({
			flexDirection: "row",
			gap: shelfGap,
			paddingRight: endRoom()
		}));
		insert(__nsh_hv193, cards);
		append(__nsh_hv192, __nsh_hv193);
		return __nsh_hv192;
	})();
	const part = (draw) => () => draw(homeFacts(read()));
	return (() => {
		const __nsh_hv194 = element("view");
		prop(__nsh_hv194, "testID", "uhf-guide");
		bindProp(__nsh_hv194, "style", () => ({
			flex: 1,
			minHeight: 0,
			marginLeft: first.columnsWidth
		}));
		const __nsh_hv195 = element("view");
		prop(__nsh_hv195, "style", {
			...mFill,
			pointerEvents: "none",
			backgroundColor: "#060508"
		});
		const __nsh_hv196 = element("view");
		prop(__nsh_hv196, "style", {
			flex: 1,
			minHeight: 0,
			flexDirection: "row"
		});
		const __nsh_hv208 = element("scroll");
		prop(__nsh_hv208, "ref", (node) => {
			page = node;
		});
		prop(__nsh_hv208, "style", {
			flex: 1,
			minWidth: 0,
			minHeight: 0
		});
		prop(__nsh_hv208, "contentStyle", {
			padding: wide ? 18 : 10,
			paddingLeft: wide ? 32 : 10
		});
		const __nsh_hv209 = element("view");
		prop(__nsh_hv209, "style", {
			flex: 1,
			minWidth: 0,
			gap: short ? 8 : 12
		});
		const __nsh_hv213 = element("view");
		prop(__nsh_hv213, "style", {
			minHeight: heroHeight,
			justifyContent: "flex-end",
			gap: short ? 4 : 12,
			paddingBottom: short ? 0 : 12,
			paddingLeft: 6
		});
		const __nsh_hv217 = element("view");
		prop(__nsh_hv217, "style", {
			flexDirection: "row",
			flexWrap: "wrap",
			gap: 7,
			paddingTop: 8
		});
		insert(__nsh_hv217, [
			() => part(({ f, width, height, wide, current, nav, cardWidth, short, heroHeight, listing, title, openGuide, browsingMenu, list, listID, listRef }) => [() => current?.select ? (() => {
				const __nsh_hv218 = element("view");
				prop(__nsh_hv218, "testID", "uhf-home-primary");
				prop(__nsh_hv218, "accessible", true);
				prop(__nsh_hv218, "role", "button");
				bindProp(__nsh_hv218, "accessibilityLabel", () => current.live ? "Watch live" : "Open program");
				bindProp(__nsh_hv218, "onPress", () => current.select);
				bindProp(__nsh_hv218, "onContextMenu", () => current.menu);
				bindProp(__nsh_hv218, "onLongPress", () => current.menu);
				prop(__nsh_hv218, "hoverStyle", { opacity: .82 });
				prop(__nsh_hv218, "style", {
					backgroundColor: browsingMenu ? "#FFFFFF26" : "#F03255",
					borderRadius: 32,
					height: wide ? 56 : 46,
					width: wide ? 220 : 154,
					justifyContent: "center",
					alignItems: "center"
				});
				const __nsh_hv219 = element("text");
				prop(__nsh_hv219, "style", {
					color: gText,
					fontSize: wide ? 20 : 16,
					fontWeight: "700"
				});
				insert(__nsh_hv219, () => current.live ? "▶   Watch live" : "More info");
				append(__nsh_hv218, __nsh_hv219);
				return __nsh_hv218;
			})() : null, () => gStep("uhf-guide-preview", "Open player", f.preview.open)]),
			() => routeButton(read, (f) => f.switchPage, (run, keys) => gPill("uhf-home-guide", "TV Guide", run, void 0, "TV Guide", 13, keys)),
			() => part(({ f, width, height, wide, current, nav, cardWidth, short, heroHeight, listing, title, openGuide, browsingMenu, list, listID, listRef }) => [() => gStep("uhf-home-menu", "•••", current?.menu, "Channel options")])
		]);
		append(__nsh_hv213, __nsh_hv217);
		insert(__nsh_hv213, () => part(({ f, width, height, wide, current, nav, cardWidth, short, heroHeight, listing, title, openGuide, browsingMenu, list, listID, listRef }) => [
			(() => {
				const __nsh_hv214 = element("view");
				prop(__nsh_hv214, "style", {
					alignSelf: "flex-start",
					borderRadius: 9,
					backgroundColor: "#150F0E99",
					paddingHorizontal: 10,
					paddingVertical: 5
				});
				insert(__nsh_hv214, () => gLine(f.favorite && f.favorites ? f.favorites.label : listing.live ? "Live" : "TV", 16, gText));
				return __nsh_hv214;
			})(),
			() => title ? (() => {
				const __nsh_hv215 = element("text");
				bindProp(__nsh_hv215, "style", () => ({
					color: gText,
					fontSize: short ? 26 : wide ? Math.min(74, width * .046) : 32,
					fontWeight: "900",
					numberOfLines: 2,
					textOverflow: "ellipsis"
				}));
				insert(__nsh_hv215, title);
				return __nsh_hv215;
			})() : null,
			() => gLine(gJoin([
				listing.title ? current?.channel || "" : "",
				listing.timeSpan,
				f.favorite && listing.live ? "Live" : ""
			]), 16, gText),
			() => !short && listing.title && f.description ? (() => {
				const __nsh_hv216 = element("text");
				prop(__nsh_hv216, "style", {
					maxWidth: 620,
					color: "#EEE9E9",
					fontSize: 16,
					numberOfLines: 3,
					textOverflow: "ellipsis"
				});
				insert(__nsh_hv216, () => f.description);
				return __nsh_hv216;
			})() : null
		]), __nsh_hv217);
		const __nsh_hv224 = element("view");
		prop(__nsh_hv224, "testID", "uhf-shelf-pages");
		prop(__nsh_hv224, "accessible", true);
		prop(__nsh_hv224, "role", "adjustable");
		prop(__nsh_hv224, "accessibilityLabel", "Channels");
		bindProp(__nsh_hv224, "accessibilityValue", () => ({ text: read().channel }));
		prop(__nsh_hv224, "accessibilityActions", [{
			name: "increment",
			label: "More channels"
		}, {
			name: "decrement",
			label: "Previous channels"
		}]);
		prop(__nsh_hv224, "onAccessibilityAction", (e) => (e.actionName === "increment" ? read().rowsDown : read().rowsUp)?.());
		prop(__nsh_hv224, "style", {
			height: 1,
			marginBottom: -1
		});
		append(__nsh_hv209, __nsh_hv213);
		append(__nsh_hv209, __nsh_hv224);
		insert(__nsh_hv209, () => part(({ f, width, height, wide, current, nav, cardWidth, short, heroHeight, listing, title, openGuide, browsingMenu, list, listID, listRef }) => [() => !wide ? (() => {
			const __nsh_hv210 = element("view");
			prop(__nsh_hv210, "style", {
				height: 48,
				flexDirection: "row",
				alignItems: "center",
				justifyContent: "space-between",
				paddingHorizontal: 8
			});
			const __nsh_hv211 = element("text");
			prop(__nsh_hv211, "accessible", true);
			prop(__nsh_hv211, "role", "header");
			prop(__nsh_hv211, "style", {
				fontSize: 26,
				fontWeight: "800",
				color: gText
			});
			const __nsh_hv212 = text("Home");
			append(__nsh_hv211, __nsh_hv212);
			append(__nsh_hv210, __nsh_hv211);
			insert(__nsh_hv210, () => gLine(f.time, 15, gText));
			return __nsh_hv210;
		})() : null]), __nsh_hv213);
		insert(__nsh_hv209, () => part(({ f, width, height, wide, current, nav, cardWidth, short, heroHeight, listing, title, openGuide, browsingMenu, list, listID, listRef }) => [(() => {
			const __nsh_hv220 = element("view");
			prop(__nsh_hv220, "style", {
				alignSelf: "center",
				flexDirection: "row",
				backgroundColor: "#00000080",
				borderRadius: 12,
				gap: 8,
				padding: 7
			});
			insert(__nsh_hv220, () => nearby(f.rows).map((row) => (() => {
				const __nsh_hv221 = element("view");
				prop(__nsh_hv221, "testID", "uhf-home-dot");
				bindProp(__nsh_hv221, "style", () => ({
					width: 7,
					height: 7,
					borderRadius: 4,
					backgroundColor: row.focused ? gText : "#FFFFFF60"
				}));
				return __nsh_hv221;
			})()));
			return __nsh_hv220;
		})(), (() => {
			const __nsh_hv222 = element("view");
			prop(__nsh_hv222, "style", {
				flexDirection: "row",
				alignItems: "center",
				justifyContent: "space-between",
				paddingRight: wide ? 30 : 0,
				gap: 6
			});
			const __nsh_hv223 = element("view");
			prop(__nsh_hv223, "accessible", true);
			prop(__nsh_hv223, "role", "button");
			bindProp(__nsh_hv223, "accessibilityLabel", () => f.groups.label || "Channels");
			bindProp(__nsh_hv223, "onPress", () => f.groups.run);
			prop(__nsh_hv223, "hoverStyle", { opacity: .76 });
			prop(__nsh_hv223, "style", {
				flex: 1,
				minWidth: 0,
				minHeight: 44,
				justifyContent: "center"
			});
			insert(__nsh_hv223, () => gLine(f.groups.label || "Channels", wide ? 22 : 17, "#D6D1D1"));
			append(__nsh_hv222, __nsh_hv223);
			insert(__nsh_hv222, () => gStep("uhf-guide-groups", "View all", f.groups.run, "Channel groups"));
			return __nsh_hv222;
		})()]), __nsh_hv224);
		insert(__nsh_hv209, [() => shelfFrame([() => part(({ f, browsingMenu }) => f.rows.map((row, n) => {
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
				const __nsh_hv225 = element("view");
				prop(__nsh_hv225, "testID", "uhf-guide-" + n);
				prop(__nsh_hv225, "accessible", true);
				bindProp(__nsh_hv225, "role", () => row.select ? "button" : void 0);
				bindProp(__nsh_hv225, "accessibilityLabel", () => gJoin([
					row.channel,
					item.title,
					item.timeSpan
				]) || "Unavailable");
				bindProp(__nsh_hv225, "onPress", () => unlessPanned(row.select));
				bindProp(__nsh_hv225, "onContextMenu", () => row.menu);
				bindProp(__nsh_hv225, "onLongPress", () => unlessPanned(row.menu));
				prop(__nsh_hv225, "hoverStyle", { borderColor: "#FFFFFFBB" });
				prop(__nsh_hv225, "ref", (node) => {
					card = node;
				});
				prop(__nsh_hv225, "onLayout", settle);
				bindProp(__nsh_hv225, "style", () => ({
					width: cardWidth + 6,
					borderRadius: 15,
					borderWidth: 3,
					borderColor: row.focused && !browsingMenu ? gText : "transparent",
					backgroundColor: row.focused && !browsingMenu ? gText : "#242326",
					overflow: "hidden"
				}));
				const __nsh_hv226 = element("view");
				bindProp(__nsh_hv226, "testID", () => row.focused ? "uhf-home-focus" : void 0);
				prop(__nsh_hv226, "style", {
					padding: 9,
					gap: 2
				});
				insert(__nsh_hv226, [() => gLine(row.state === "unavailable" ? "Unavailable" : item.title || row.channel, 15, row.focused && !browsingMenu ? gInk : gText), () => gLine(item.title ? row.channel : "", 13, row.focused && !browsingMenu ? "#464446" : gMuted)]);
				append(__nsh_hv225, __nsh_hv226);
				insert(__nsh_hv225, () => gTile(row, cardWidth, cardWidth * .48), __nsh_hv226);
				return __nsh_hv225;
			})();
		}))]), () => part(({ current }) => [() => current?.next.title ? gLine(gJoin([
			"Next",
			current.next.timeSpan,
			current.next.title
		]), 16, gText) : null])]);
		append(__nsh_hv208, __nsh_hv209);
		append(__nsh_hv196, __nsh_hv208);
		insert(__nsh_hv196, () => part(({ f, height, wide, nav, openGuide, list, listID, listRef, menu }) => [() => wide && nav.length ? (() => {
			const __nsh_hv197 = element("scroll");
			prop(__nsh_hv197, "scrollbar", false);
			bindProp(__nsh_hv197, "style", () => ({
				width: navWidth(),
				flexShrink: 0,
				marginLeft: 18,
				marginVertical: 18
			}));
			const __nsh_hv198 = element("view");
			bindProp(__nsh_hv198, "style", () => ({
				minHeight: height - 36,
				backgroundColor: "#1F191ACC",
				borderColor: "#FFFFFF22",
				borderWidth: 1,
				borderRadius: 24,
				padding: 10,
				gap: menu.gap
			}));
			const __nsh_hv199 = element("view");
			bindProp(__nsh_hv199, "style", () => ({
				flexDirection: "row",
				alignItems: "center",
				justifyContent: "space-between",
				paddingHorizontal: 12,
				paddingVertical: menu.head
			}));
			const __nsh_hv200 = element("image");
			prop(__nsh_hv200, "testID", "uhf-home-logo");
			prop(__nsh_hv200, "src", patinaMark);
			prop(__nsh_hv200, "accessibilityLabel", "Patina");
			prop(__nsh_hv200, "style", {
				width: 40,
				height: 40
			});
			append(__nsh_hv199, __nsh_hv200);
			insert(__nsh_hv199, () => gLine(f.time, 15));
			const __nsh_hv201 = element("view");
			prop(__nsh_hv201, "accessible", true);
			prop(__nsh_hv201, "role", "button");
			prop(__nsh_hv201, "accessibilityLabel", "Home");
			prop(__nsh_hv201, "testID", "uhf-home-reset");
			bindProp(__nsh_hv201, "onPress", () => f.home);
			prop(__nsh_hv201, "hoverStyle", { opacity: .84 });
			bindProp(__nsh_hv201, "style", () => ({
				height: menu.row,
				minHeight: 44,
				borderRadius: 34,
				paddingHorizontal: 12,
				backgroundColor: "#FFFFFF18",
				flexDirection: "row",
				gap: 13,
				alignItems: "center"
			}));
			insert(__nsh_hv201, [() => gLine("⌂", 23, gText), () => gLine("Home", menu.text, gText)]);
			append(__nsh_hv198, __nsh_hv199);
			append(__nsh_hv198, __nsh_hv201);
			insert(__nsh_hv198, () => [...nav.keys()].sort((a, b) => Number(atFoot(nav[a])) - Number(atFoot(nav[b]))).map((n, place, all) => {
				const item = nav[n];
				const foot = atFoot(item) && (!place || !atFoot(nav[all[place - 1]]));
				const active = f.destinationFocus === n + 1;
				const reveal = gReveal(active);
				const color = active ? gInk : "#E1DCDB";
				const button = (() => {
					const __nsh_hv202 = element("view");
					prop(__nsh_hv202, "accessible", true);
					prop(__nsh_hv202, "role", "button");
					prop(__nsh_hv202, "testID", "uhf-home-nav-" + n);
					bindProp(__nsh_hv202, "accessibilityLabel", () => item.label);
					bindProp(__nsh_hv202, "onPress", () => item.selected ? openGuide : item.run);
					((__nsh_ho, __nsh_hk) => ref(__nsh_ho[__nsh_hk], __nsh_hv202) || (__nsh_ho[__nsh_hk] = __nsh_hv202))(reveal, "ref");
					bindProp(__nsh_hv202, "onLayout", () => reveal.onLayout);
					prop(__nsh_hv202, "hoverStyle", { opacity: .76 });
					bindProp(__nsh_hv202, "style", () => ({
						backgroundColor: active ? gText : "transparent",
						flexDirection: "row",
						alignItems: "center",
						gap: 10,
						height: menu.row,
						minHeight: 44,
						borderRadius: 34,
						paddingHorizontal: 12
					}));
					const __nsh_hv203 = element("image");
					bindProp(__nsh_hv203, "src", () => item.icon);
					prop(__nsh_hv203, "style", {
						width: 20,
						height: 20,
						tintColor: color
					});
					const __nsh_hv204 = element("view");
					prop(__nsh_hv204, "testID", active ? "uhf-nav-focus" : void 0);
					prop(__nsh_hv204, "style", {
						flex: 1,
						minWidth: 0
					});
					insert(__nsh_hv204, () => gLine(item.label, menu.text, color));
					append(__nsh_hv202, __nsh_hv203);
					append(__nsh_hv202, __nsh_hv204);
					return __nsh_hv202;
				})();
				return n === 0 ? (() => {
					const __nsh_hv205 = element("view");
					bindProp(__nsh_hv205, "style", () => ({ gap: menu.gap }));
					insert(__nsh_hv205, [button, () => list ? (() => {
						const __nsh_hv206 = element("view");
						prop(__nsh_hv206, "testID", listID);
						prop(__nsh_hv206, "accessible", true);
						prop(__nsh_hv206, "role", "button");
						bindProp(__nsh_hv206, "accessibilityLabel", () => list.label);
						bindProp(__nsh_hv206, "onPress", () => list.run);
						((__nsh_ho, __nsh_hk) => ref(__nsh_ho[__nsh_hk], __nsh_hv206) || (__nsh_ho[__nsh_hk] = __nsh_hv206))(listRef, "ref");
						bindProp(__nsh_hv206, "onLayout", () => listRef.onLayout);
						prop(__nsh_hv206, "hoverStyle", { opacity: .76 });
						bindProp(__nsh_hv206, "style", () => ({
							flexDirection: "row",
							alignItems: "center",
							gap: 10,
							minHeight: 44,
							height: menu.row,
							paddingHorizontal: 12,
							borderRadius: 28,
							backgroundColor: f.listFocus ? gText : "transparent"
						}));
						insert(__nsh_hv206, [() => gLine(f.favorites?.run ? "♥" : "☷", 21, f.listFocus ? gInk : gText), () => gLine(list.label, menu.text, f.listFocus ? gInk : gText)]);
						return __nsh_hv206;
					})() : null]);
					return __nsh_hv205;
				})() : foot ? [(() => {
					const __nsh_hv207 = element("view");
					prop(__nsh_hv207, "style", { flex: 1 });
					return __nsh_hv207;
				})(), button] : button;
			}));
			append(__nsh_hv197, __nsh_hv198);
			return __nsh_hv197;
		})() : null]), __nsh_hv208);
		append(__nsh_hv194, __nsh_hv195);
		append(__nsh_hv194, __nsh_hv196);
		insert(__nsh_hv194, () => part(({ current }) => mPhoto(current?.channel ? gHash(current.channel) % 7 : 0, ["linear-gradient(to bottom, #15090122 0%, #18080255 38%, #060508ED 77%, #060508 100%)", "linear-gradient(to right, #130909B0 0%, #29140B66 48%, #13050900 100%)"])), __nsh_hv196);
		insert(__nsh_hv194, () => part(({ f, width, height, wide, current, nav, cardWidth, short, heroHeight, listing, title, openGuide, browsingMenu, list, listID, listRef }) => [() => !wide && nav.length ? (() => {
			const __nsh_hv227 = element("scroll");
			prop(__nsh_hv227, "horizontal", true);
			prop(__nsh_hv227, "scrollbar", false);
			prop(__nsh_hv227, "testID", "uhf-home-tabs");
			prop(__nsh_hv227, "style", {
				height: 76,
				flexShrink: 0,
				backgroundColor: "#141417F5",
				borderTopWidth: 1,
				borderColor: "#FFFFFF1F"
			});
			prop(__nsh_hv227, "contentStyle", {
				paddingHorizontal: 10,
				paddingVertical: 8,
				gap: 4,
				flexDirection: "row"
			});
			insert(__nsh_hv227, [() => compactTab("uhf-home-reset", "Home", "⌂", f.home, false, !browsingMenu), () => nav.map((item, n) => {
				const tab = compactTab("uhf-home-nav-" + n, item.label, (() => {
					const __nsh_hv228 = element("image");
					bindProp(__nsh_hv228, "src", () => item.icon);
					bindProp(__nsh_hv228, "style", () => ({
						width: 21,
						height: 21,
						tintColor: f.destinationFocus === n + 1 ? gInk : gText
					}));
					return __nsh_hv228;
				})(), item.selected ? openGuide : item.run, f.destinationFocus === n + 1);
				return n === 0 && list ? (() => {
					const __nsh_hv229 = element("view");
					prop(__nsh_hv229, "style", {
						flexDirection: "row",
						gap: 4
					});
					insert(__nsh_hv229, [tab, () => compactTab(listID, list.label, f.favorites?.run ? "♥" : "☷", list.run, !!f.listFocus)]);
					return __nsh_hv229;
				})() : tab;
			})]);
			return __nsh_hv227;
		})() : null]));
		return __nsh_hv194;
	})();
}
function renderGuide(f) {
	return f.timeline || !f.rows.length || !f.covered && !f.switchPage ? renderSchedule(f) : mountedHome(() => f);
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
		const __nsh_hv230 = element("view");
		prop(__nsh_hv230, "accessible", true);
		bindProp(__nsh_hv230, "role", () => row.select ? "button" : void 0);
		prop(__nsh_hv230, "accessibilityLabel", label || "Unavailable");
		bindProp(__nsh_hv230, "accessibilityState", () => ({ disabled: !row.select }));
		bindProp(__nsh_hv230, "onPress", () => unlessPanned(row.select));
		bindProp(__nsh_hv230, "onContextMenu", () => row.menu);
		bindProp(__nsh_hv230, "onLongPress", () => unlessPanned(row.menu));
		bindProp(__nsh_hv230, "hoverStyle", () => row.select ? { backgroundColor: "#FFFFFF16" } : void 0);
		prop(__nsh_hv230, "style", {
			position: "absolute",
			left: 0,
			right: 0,
			top: 0,
			height
		});
		return __nsh_hv230;
	})();
}
function tileLogo(read) {
	return untracked(() => read().mountedLogo);
}
function liveTile(row, width, height, logo) {
	const playing = computed(() => !!row()?.playing);
	return (() => {
		const __nsh_hv231 = element("view");
		prop(__nsh_hv231, "style", {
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
		const __nsh_hv232 = element("view");
		bindProp(__nsh_hv232, "style", () => ({
			width: width - 8,
			height: Math.max(18, height - 23),
			overflow: "hidden",
			borderRadius: 6,
			pointerEvents: "none"
		}));
		insert(__nsh_hv232, () => logo ? logo(() => {
			const r = row();
			return r && (hostRow.get(r) ?? r);
		}) : row()?.logo?.());
		const __nsh_hv233 = element("text");
		prop(__nsh_hv233, "style", {
			color: gText,
			textAlign: "center",
			fontSize: width < 96 ? 11 : 13,
			fontWeight: "700",
			numberOfLines: 1,
			textOverflow: "ellipsis"
		});
		insert(__nsh_hv233, () => row()?.channel || "");
		append(__nsh_hv231, __nsh_hv232);
		append(__nsh_hv231, __nsh_hv233);
		insert(__nsh_hv231, () => playing() ? (() => {
			const __nsh_hv234 = element("view");
			prop(__nsh_hv234, "style", {
				position: "absolute",
				top: 4,
				right: 4,
				backgroundColor: "#E62C53",
				borderRadius: 8,
				paddingHorizontal: 6,
				paddingVertical: 2
			});
			insert(__nsh_hv234, () => gLine("▶", 10, gText));
			return __nsh_hv234;
		})() : null);
		return __nsh_hv231;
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
const rowList = (f) => platform.idiom === "desktop" ? f.list : void 0;
function scrolledRows(read, wide, theme, lines) {
	const pitch = rowHeight(wide) + rowGap;
	const first = untracked(() => rowList(read()));
	const count = computed(() => rowList(read())?.count ?? 0);
	const places = computed(() => Array.from({ length: count() }, (_, place) => place));
	const height = signal(0);
	const opening = Math.max(0, first.focus - 3);
	const top = signal(opening * pitch);
	const logo = tileLogo(read);
	const time = computed(() => read().time || "");
	const input = createGuideInput(read);
	let serial = 0;
	const offer = computed(() => {
		read();
		return ++serial;
	});
	let list$4 = null;
	let asked = -1;
	effect(() => {
		const rows = rowList(read());
		const from = Math.floor(top() / pitch), to = Math.ceil((top() + height()) / pitch);
		if (!rows || !height()) return;
		const held = (place) => place < 0 || place >= rows.count || !!rows.at(place);
		if (asked >= 0 && held(from) && held(from - 4) && held(to) && held(to + 3)) return;
		const want = Math.max(0, from - 10);
		if (want === asked) return;
		asked = want;
		untracked(() => rows.show(want));
	});
	let wheeled = 0;
	let seen = {
		focus: first.focus,
		time: untracked(time),
		name: untracked(() => read().groups.label)
	};
	effect(() => {
		const f = read(), rows = rowList(f), room = height();
		if (!rows || !room) return;
		const now = {
			focus: rows.focus,
			time: f.time,
			name: f.groups.label
		};
		const moved = now.focus !== seen.focus || now.name !== seen.name || now.time !== seen.time && f.keys && Date.now() - wheeled > 300;
		seen = now;
		if (!moved) return;
		const start = now.focus * pitch, at = untracked(top);
		if (start < at) list$4?.scrollToIndex({
			index: now.focus,
			animated: false
		});
		else if (start + pitch - rowGap > at + room) list$4?.scrollToIndex({
			index: now.focus,
			viewPosition: 1,
			animated: false
		});
	});
	const wheel = (e) => {
		if (!e.modifiers.shift && Math.abs(e.delta.x) <= Math.abs(e.delta.y)) return;
		wheeled = Date.now();
		input.wheel()?.(e);
	};
	return (() => {
		const __nsh_hv235 = element("view");
		prop(__nsh_hv235, "onWheel", wheel);
		prop(__nsh_hv235, "onLayout", (e) => {
			const room = e.bounds.size.height;
			top.set(Math.max(0, Math.min(top(), count() * pitch - rowGap - room)));
			height.set(room);
		});
		prop(__nsh_hv235, "style", {
			flex: 1,
			minHeight: 0
		});
		const __nsh_hv236 = element("view");
		bindProp(__nsh_hv236, "style", () => ({
			position: "absolute",
			left: 0,
			right: 0,
			top: 0,
			pointerEvents: "none",
			overflow: "hidden",
			height: Math.max(0, Math.min(height(), count() * pitch - rowGap - top()))
		}));
		insert(__nsh_hv236, lines);
		append(__nsh_hv235, __nsh_hv236);
		insert(__nsh_hv235, component(list, {
			testID: "uhf-rows",
			ref: (node) => {
				list$4 = node;
			},
			get each() {
				return places();
			},
			keyExtractor: (place) => String(place),
			get estimatedItemSize() {
				return rowHeight(wide);
			},
			initialScrollIndex: opening,
			contentStyle: { gap: rowGap },
			onScroll: (e) => top.set(Math.max(0, e.offset.y)),
			style: { flex: 1 },
			get children() {
				return (place) => {
					return liveRow(computed(() => ({
						view: 0,
						offer: offer() + "/" + place(),
						index: place(),
						row: rowList(read())?.at(place())
					})), wide, () => void 0, time, theme, () => 0, logo);
				};
			}
		}), __nsh_hv236);
		return __nsh_hv235;
	})();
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
		const __nsh_hv237 = element("view");
		prop(__nsh_hv237, "ref", (v) => {
			node = v;
		});
		prop(__nsh_hv237, "onLayout", () => {
			laidOut = true;
			reveal();
		});
		prop(__nsh_hv237, "style", {
			height,
			flexShrink: 0,
			flexDirection: "row",
			alignItems: "center",
			gap: columnGap
		});
		const __nsh_hv238 = element("view");
		bindProp(__nsh_hv238, "testID", () => "uhf-guide-" + place().index);
		prop(__nsh_hv238, "style", {
			flex: 1,
			minWidth: 0,
			height
		});
		const __nsh_hv239 = element("view");
		prop(__nsh_hv239, "accessibilityElementsHidden", true);
		prop(__nsh_hv239, "style", {
			flex: 1,
			flexDirection: "row",
			alignItems: "center",
			gap: columnGap,
			pointerEvents: "none"
		});
		const __nsh_hv240 = element("view");
		bindProp(__nsh_hv240, "testID", () => focused() ? "uhf-guide-focus" : void 0);
		prop(__nsh_hv240, "style", {
			flex: 1,
			minWidth: 0,
			height,
			overflow: "hidden",
			borderRadius: 10,
			backgroundColor: "#17171E"
		});
		const __nsh_hv241 = element("view");
		bindProp(__nsh_hv241, "style", () => ({
			flex: 1,
			left: drift()
		}));
		insert(__nsh_hv241, () => airCells(row, place().index, time, wide, theme));
		const __nsh_hv242 = element("view");
		bindProp(__nsh_hv242, "style", () => ({
			...mFill,
			borderRadius: 10,
			borderWidth: 2,
			borderColor: focused() ? gText : "transparent"
		}));
		append(__nsh_hv240, __nsh_hv241);
		append(__nsh_hv240, __nsh_hv242);
		append(__nsh_hv239, __nsh_hv240);
		insert(__nsh_hv239, () => liveTile(row, width, height, logo), __nsh_hv240);
		append(__nsh_hv238, __nsh_hv239);
		insert(__nsh_hv238, each(() => [place()], (p) => rowTarget(p().row, height), (p) => p.offer));
		const __nsh_hv243 = element("view");
		prop(__nsh_hv243, "style", { width: menuWidth });
		insert(__nsh_hv243, () => hasMenu() ? (() => {
			const __nsh_hv244 = element("view");
			prop(__nsh_hv244, "style", {
				height: 44,
				borderRadius: 22,
				alignItems: "center",
				justifyContent: "center",
				backgroundColor: gSurface
			});
			const __nsh_hv245 = element("text");
			prop(__nsh_hv245, "accessible", false);
			prop(__nsh_hv245, "style", {
				color: gText,
				fontSize: 15,
				fontWeight: "600"
			});
			const __nsh_hv246 = text("•••");
			append(__nsh_hv245, __nsh_hv246);
			append(__nsh_hv244, __nsh_hv245);
			insert(__nsh_hv244, each(() => [place()], (p) => {
				const { row: item, index } = p();
				return item?.menu ? (() => {
					const __nsh_hv247 = element("view");
					prop(__nsh_hv247, "testID", "uhf-guide-" + index + "-menu");
					prop(__nsh_hv247, "accessible", true);
					prop(__nsh_hv247, "role", "button");
					bindProp(__nsh_hv247, "accessibilityLabel", () => "Options for " + item.channel);
					bindProp(__nsh_hv247, "onPress", () => item.menu);
					prop(__nsh_hv247, "hoverStyle", { backgroundColor: "#FFFFFF16" });
					prop(__nsh_hv247, "style", {
						position: "absolute",
						top: 0,
						bottom: 0,
						left: 0,
						right: 0,
						borderRadius: 22
					});
					return __nsh_hv247;
				})() : null;
			}, (p) => p.offer));
			return __nsh_hv244;
		})() : null);
		append(__nsh_hv237, __nsh_hv238);
		append(__nsh_hv237, __nsh_hv243);
		return __nsh_hv237;
	})();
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
		...rowList(f) ? { list: quietList(rowList(f), hush) } : null,
		rows: f.rows.map((row) => quietRow(row, hush))
	};
}
function quietList(list, hush) {
	const quiet = /* @__PURE__ */ new Map();
	return {
		...list,
		at: (place) => {
			if (!quiet.has(place)) {
				const row = list.at(place);
				quiet.set(place, row && quietRow(row, hush));
			}
			return quiet.get(place);
		}
	};
}
function guideView(f) {
	return behindDrawer(f) ? (() => {
		const __nsh_hv248 = element("view");
		prop(__nsh_hv248, "accessibilityElementsHidden", true);
		prop(__nsh_hv248, "style", {
			flex: 1,
			minHeight: 0
		});
		insert(__nsh_hv248, () => renderGuide(quietGuide(f)));
		return __nsh_hv248;
	})() : renderGuide(f);
}
function mountedGuide(live) {
	const behind = computed(() => behindDrawer(live()));
	const read = computed(() => behind() ? quietGuide(live()) : live());
	const shape = computed(() => {
		const f = read();
		if (!f.timeline || !f.rows.length || f.emptyMessage || f.columnsWidth) return "";
		return [
			!!rowList(f),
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
	let guide;
	const tvPage = computed(() => {
		if (platform.idiom !== "tv") return "";
		const f = live();
		if (f.covered || f.columnsOpen || f.columnsWidth || !f.rows.length || f.emptyMessage) return "";
		return f.timeline ? "timeline" : f.switchPage ? "home" : "";
	});
	let fromHome = false;
	effect(() => {
		const page = tvPage();
		if (fromHome && page === "timeline") guide?.focus();
		fromHome = page === "home";
	});
	return (() => {
		const __nsh_hv249 = element("view");
		ref(guide, __nsh_hv249) || (guide = __nsh_hv249);
		bindProp(__nsh_hv249, "accessibilityElementsHidden", () => behind());
		bindProp(__nsh_hv249, "focusable", () => tvPage() === "timeline");
		prop(__nsh_hv249, "style", {
			flex: 1,
			minHeight: 0
		});
		insert(__nsh_hv249, () => shape() ? untracked(() => renderSchedule(read(), read)) : home() ? untracked(() => mountedHome(read)) : renderGuide(read()));
		return __nsh_hv249;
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
			const __nsh_hv250 = element("view");
			prop(__nsh_hv250, "testID", id);
			prop(__nsh_hv250, "accessible", true);
			prop(__nsh_hv250, "role", role);
			bindProp(__nsh_hv250, "accessibilityLabel", () => name());
			bindProp(__nsh_hv250, "accessibilityState", () => state?.());
			bindProp(__nsh_hv250, "onPress", () => offered ? () => {
				if (live && run() === offered) offered();
			} : void 0);
			prop(__nsh_hv250, "style", {
				position: "absolute",
				left: 0,
				right: 0,
				top: 0,
				bottom: 0,
				borderRadius: radius
			});
			return __nsh_hv250;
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
		const __nsh_hv251 = element("view");
		prop(__nsh_hv251, "ref", (v) => {
			node = v;
			if (!v) laidOut = false;
		});
		prop(__nsh_hv251, "onLayout", () => {
			laidOut = true;
			reveal();
		});
		bindProp(__nsh_hv251, "hoverStyle", () => enabled() ? { opacity: p.keys() ? 1 : .77 } : void 0);
		bindProp(__nsh_hv251, "style", () => ({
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
		const __nsh_hv252 = element("text");
		prop(__nsh_hv252, "accessibilityElementsHidden", true);
		bindProp(__nsh_hv252, "style", () => ({
			color: focused() ? gInk : destructive() ? gLive : enabled() ? gText : gMuted,
			fontSize: 15,
			fontWeight: "600",
			numberOfLines: 1,
			textOverflow: "ellipsis"
		}));
		insert(__nsh_hv252, () => label());
		append(__nsh_hv251, __nsh_hv252);
		insert(__nsh_hv251, () => offerHit(p.id, p.run, name, 22, () => ({
			disabled: !enabled(),
			selected: selected()
		})));
		return __nsh_hv251;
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
		const __nsh_hv253 = element("view");
		prop(__nsh_hv253, "ref", (v) => {
			node = v;
			if (!v) laidOut = false;
		});
		prop(__nsh_hv253, "onLayout", () => {
			laidOut = true;
			reveal();
		});
		bindProp(__nsh_hv253, "testID", () => focused() ? "uhf-rail-focus" : void 0);
		bindProp(__nsh_hv253, "hoverStyle", () => ({ backgroundColor: keys() || focused() ? rest() : "#FFFFFF44" }));
		bindProp(__nsh_hv253, "style", () => ({
			height: 46,
			flexShrink: 0,
			alignItems: "center",
			justifyContent: "center",
			borderRadius: 25,
			backgroundColor: rest()
		}));
		insert(__nsh_hv253, [() => {
			const src = icon();
			return src ? (() => {
				const __nsh_hv254 = element("image");
				prop(__nsh_hv254, "src", src);
				bindProp(__nsh_hv254, "style", () => ({
					width: 19,
					height: 19,
					tintColor: focused() ? gInk : gText
				}));
				return __nsh_hv254;
			})() : null;
		}, hit]);
		return __nsh_hv253;
	})();
}
function railFrame(count, bottom, draw, gap) {
	const all = Array.from({ length: count }, (_, n) => n);
	return (() => {
		const __nsh_hv255 = element("scroll");
		prop(__nsh_hv255, "testID", "uhf-rail");
		prop(__nsh_hv255, "scrollbar", false);
		prop(__nsh_hv255, "style", {
			width: 76,
			flexShrink: 0,
			backgroundColor: "#09090D"
		});
		prop(__nsh_hv255, "contentStyle", {
			paddingHorizontal: 12,
			paddingVertical: gap,
			gap,
			minHeight: "100%"
		});
		const __nsh_hv256 = element("view");
		prop(__nsh_hv256, "style", { flex: 1 });
		append(__nsh_hv255, __nsh_hv256);
		insert(__nsh_hv255, () => all.filter((n) => !bottom(n)).map(draw), __nsh_hv256);
		insert(__nsh_hv255, () => all.filter(bottom).map(draw));
		return __nsh_hv255;
	})();
}
const sectionRailAtRest = "hidden";
function sectionRail({ items }) {
	return railFrame(items.length, (n) => items[n].bottom, (n) => {
		const item = items[n];
		return railButton(() => item, () => item.focused, (() => {
			const __nsh_hv257 = element("view");
			prop(__nsh_hv257, "testID", "uhf-rail-" + n);
			prop(__nsh_hv257, "accessible", true);
			prop(__nsh_hv257, "role", "tab");
			bindProp(__nsh_hv257, "accessibilityLabel", () => item.label);
			bindProp(__nsh_hv257, "accessibilityState", () => ({ selected: item.selected }));
			bindProp(__nsh_hv257, "onPress", () => item.run);
			prop(__nsh_hv257, "style", {
				position: "absolute",
				left: 0,
				right: 0,
				top: 0,
				bottom: 0,
				borderRadius: 25
			});
			return __nsh_hv257;
		})());
	}, 6);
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
function scheduleNav(read) {
	const count = computed(() => read().navigation?.length || 0);
	const last = computed(() => (read().navigation ?? []).map((item) => item.bottom ? 1 : 0).join(""));
	const keys = computed(() => read().keys);
	const shown = computed(() => count() > 0 && !!read().destinationFocus);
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
		const __nsh_hv258 = element("scroll");
		prop(__nsh_hv258, "horizontal", true);
		prop(__nsh_hv258, "style", {
			height: 50,
			flexShrink: 0
		});
		prop(__nsh_hv258, "contentStyle", {
			flexDirection: "row",
			alignItems: "center",
			gap: 7
		});
		insert(__nsh_hv258, [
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
		return __nsh_hv258;
	})();
}
const byTouch = () => platform.idiom === "phone" || platform.idiom === "pad";
const middle = (f) => Math.floor(f.rows.length / 2);
const nearby = (rows) => {
	const at = Math.max(0, rows.findIndex((row) => row.focused));
	const first = Math.max(0, Math.min(at - 4, rows.length - 9));
	return rows.slice(first, first + 9);
};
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
		const __nsh_hv259 = element("view");
		prop(__nsh_hv259, "accessible", false);
		bindProp(__nsh_hv259, "onTouchStart", () => glide.stop);
		prop(__nsh_hv259, "onPress", () => {});
		prop(__nsh_hv259, "style", mFill);
		return __nsh_hv259;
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
function renderSchedule(f, live) {
	const read = live ?? (() => f);
	const wide = windowSize().width - f.columnsWidth >= 740;
	if (!f.columnsOpen && f.emptyMessage && f.allChannels?.run && !f.rows.length) return (() => {
		const __nsh_hv260 = element("view");
		prop(__nsh_hv260, "testID", "uhf-guide");
		prop(__nsh_hv260, "style", {
			flex: 1,
			flexDirection: "row",
			backgroundColor: "#121115"
		});
		const __nsh_hv261 = element("view");
		prop(__nsh_hv261, "style", {
			flex: 1,
			minWidth: 0,
			justifyContent: "center",
			alignItems: "center",
			padding: 20
		});
		const __nsh_hv262 = element("view");
		prop(__nsh_hv262, "style", {
			maxWidth: 590,
			width: "100%",
			gap: 18
		});
		const __nsh_hv263 = element("text");
		prop(__nsh_hv263, "accessible", true);
		prop(__nsh_hv263, "role", "header");
		prop(__nsh_hv263, "style", {
			color: gText,
			fontSize: wide ? 46 : 30,
			fontWeight: "800"
		});
		insert(__nsh_hv263, () => f.groups.label);
		const __nsh_hv264 = element("text");
		prop(__nsh_hv264, "style", {
			color: "#DFDCE1",
			fontSize: wide ? 19 : 16,
			lineHeight: wide ? 28 : 23
		});
		insert(__nsh_hv264, () => f.emptyMessage);
		const __nsh_hv265 = element("view");
		prop(__nsh_hv265, "style", mRow);
		insert(__nsh_hv265, [() => gPill("uhf-schedule-all", f.allChannels.label, f.allChannels.run, { selected: true }), () => gStep("uhf-guide-groups", "Channel groups", f.groups.run)]);
		append(__nsh_hv262, __nsh_hv263);
		append(__nsh_hv262, __nsh_hv264);
		append(__nsh_hv262, __nsh_hv265);
		insert(__nsh_hv262, () => gControl("uhf-guide-empty-action", f.emptyAction, "Open"), __nsh_hv265);
		append(__nsh_hv261, __nsh_hv262);
		insert(__nsh_hv261, () => mPhoto(0, ["linear-gradient(to right,#08060AF5 0%,#161218EB 50%,#140C13B8 100%)"]), __nsh_hv262);
		append(__nsh_hv260, __nsh_hv261);
		insert(__nsh_hv260, () => scheduleNav(read), __nsh_hv261);
		return __nsh_hv260;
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
	const scrolls = !!live && f.rows.length > 0 && !!rowList(f);
	const bands = scrolls ? null : liveBands(read, wide, theme, drift);
	const lines = f.rows.length ? airLines(() => read().time || "", wide, drift) : null;
	const back = () => {
		const f = read();
		return f.home && (f.pageRoute ?? f.home);
	};
	const canGoBack = computed(() => !!back());
	const notes = [
		() => f.emptyMessage ? (() => {
			const __nsh_hv266 = element("text");
			prop(__nsh_hv266, "style", {
				fontSize: 17,
				color: gText,
				lineHeight: 24
			});
			insert(__nsh_hv266, () => f.emptyMessage);
			return __nsh_hv266;
		})() : null,
		() => !f.rows.length && f.addPlaylist ? gControl("uhf-add-playlist", f.addPlaylist, "Add playlist") : null,
		() => gControl("uhf-guide-empty-action", f.emptyAction, "Open")
	];
	const summary = gSummary(read, wide, beside, untracked(slot).height);
	const tools = scheduleTools(read, wide);
	const below = beside && !wide;
	untracked(() => {
		const { x, width } = slot(), phone = beside && onPhone();
		groupsAt = below ? {
			left: 10,
			top: slotBottom(slot()) + 50
		} : {
			left: beside ? x + width + (wide ? 22 : 10) : 10,
			top: (beside ? 12 : slotBottom(slot())) + (phone ? 46 : !beside || windowSize().height < 590 ? 108 : 168) + 60
		};
	});
	return (() => {
		const __nsh_hv267 = element("view");
		prop(__nsh_hv267, "testID", "uhf-guide");
		prop(__nsh_hv267, "style", {
			flex: 1,
			minHeight: 0
		});
		const __nsh_hv268 = element("view");
		bindProp(__nsh_hv268, "style", () => ({
			minHeight: slotBottom(slot()),
			flexShrink: 0,
			flexDirection: "row"
		}));
		const __nsh_hv269 = element("view");
		bindProp(__nsh_hv269, "style", () => ({ width: slot().x + slot().width }));
		append(__nsh_hv268, __nsh_hv269);
		insert(__nsh_hv268, () => beside ? (() => {
			const __nsh_hv270 = element("view");
			prop(__nsh_hv270, "style", {
				flex: 1,
				minWidth: 0,
				paddingTop: 12,
				paddingHorizontal: wide ? 22 : 10,
				gap: 8
			});
			insert(__nsh_hv270, [summary, below ? null : tools]);
			return __nsh_hv270;
		})() : null);
		const __nsh_hv272 = element("view");
		prop(__nsh_hv272, "style", {
			flex: 1,
			minHeight: 0,
			flexDirection: "row"
		});
		const __nsh_hv274 = element("view");
		prop(__nsh_hv274, "style", {
			flex: 1,
			minWidth: 0,
			paddingHorizontal: wide ? 22 : 10,
			gap: 8
		});
		insert(__nsh_hv274, [() => f.rows.length ? gHeading(read, wide, theme, drift, (size) => track.set(size)) : null, () => scrolls ? scrolledRows(read, wide, theme, lines) : glide && f.rows.length ? (() => {
			const __nsh_hv275 = element("view");
			prop(__nsh_hv275, "testID", "uhf-rows");
			spread(__nsh_hv275, glide.pan);
			spread(__nsh_hv275, panWatch);
			prop(__nsh_hv275, "panActivation", {});
			prop(__nsh_hv275, "onLayout", (e) => glide.measure(e.bounds.size.height));
			prop(__nsh_hv275, "style", {
				flex: 1,
				minHeight: 0,
				overflow: "hidden"
			});
			const __nsh_hv276 = element("view");
			bindProp(__nsh_hv276, "style", () => ({
				gap: rowGap,
				flexShrink: 0,
				top: -glide.along()
			}));
			insert(__nsh_hv276, [bands, lines]);
			append(__nsh_hv275, __nsh_hv276);
			insert(__nsh_hv275, () => glideStopper(glide));
			return __nsh_hv275;
		})() : (() => {
			const __nsh_hv277 = element("scroll");
			prop(__nsh_hv277, "testID", "uhf-rows");
			bindProp(__nsh_hv277, "scrollable", () => input.scrollable());
			prop(__nsh_hv277, "style", {
				flex: 1,
				minHeight: 0
			});
			prop(__nsh_hv277, "contentStyle", {
				gap: rowGap,
				paddingBottom: 14
			});
			const __nsh_hv278 = element("view");
			bindProp(__nsh_hv278, "onWheel", () => input.wheel());
			prop(__nsh_hv278, "style", {
				gap: rowGap,
				flexShrink: 0
			});
			insert(__nsh_hv278, [bands, lines]);
			append(__nsh_hv277, __nsh_hv278);
			insert(__nsh_hv277, notes);
			return __nsh_hv277;
		})()]);
		append(__nsh_hv272, __nsh_hv274);
		insert(__nsh_hv272, [() => f.columnsWidth > 0 ? (() => {
			const __nsh_hv273 = element("view");
			bindProp(__nsh_hv273, "style", () => ({
				width: f.columnsWidth,
				flexShrink: 0,
				pointerEvents: "none"
			}));
			return __nsh_hv273;
		})() : null, () => scheduleNav(read)], __nsh_hv274);
		append(__nsh_hv267, __nsh_hv268);
		append(__nsh_hv267, __nsh_hv272);
		insert(__nsh_hv267, () => aroundPicture(slot, playing, "#101015", "#090910DF"), __nsh_hv268);
		insert(__nsh_hv267, () => beside && !below ? null : (() => {
			const __nsh_hv271 = element("view");
			prop(__nsh_hv271, "style", {
				paddingHorizontal: 10,
				gap: 8,
				flexShrink: 0
			});
			insert(__nsh_hv271, [beside ? null : summary, tools]);
			return __nsh_hv271;
		})(), __nsh_hv272);
		insert(__nsh_hv267, [() => pictureButton(read, slot), () => canGoBack() ? (() => {
			const __nsh_hv279 = element("view");
			prop(__nsh_hv279, "style", {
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
			const __nsh_hv280 = element("text");
			prop(__nsh_hv280, "accessibilityElementsHidden", true);
			prop(__nsh_hv280, "style", {
				color: gText,
				fontSize: 30,
				lineHeight: 34,
				fontWeight: "600"
			});
			const __nsh_hv281 = text("‹");
			append(__nsh_hv280, __nsh_hv281);
			append(__nsh_hv279, __nsh_hv280);
			insert(__nsh_hv279, () => offerHit("uhf-home-open", back, () => "Back", backSize / 2));
			return __nsh_hv279;
		})() : null]);
		return __nsh_hv267;
	})();
}
const views = {
	guide: guideView,
	movies: renderMedia,
	shows: renderMedia,
	recordings: renderRecordings
};

//#endregion
export { api, extensionTheme, guideLayout, guideNavigation, guidePreview, guideReturn, guideRows, mediaGrid, mountedGuide, mountedViews, popups, sectionRail, sectionRailAtRest, views };