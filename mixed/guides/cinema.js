import { append, bindProp, component, each, element, insert, prop, ref, spread, text } from "nsh:rt";
import { cleanup, computed, effect, platform, signal, untracked, windowSize } from "nsh";

//#region patina-sdk/timeline.tsx
const line = {
	numberOfLines: 1,
	textOverflow: "ellipsis"
};
function clockMinutes(label) {
	const time = label.slice(label.lastIndexOf("·") + 1).trim();
	const match = /^(\d{1,2}):(\d{2})\s*(am|pm)?$/i.exec(time);
	if (!match) return;
	const hour = Number(match[1]), minute = Number(match[2]);
	const period = match[3]?.toLowerCase();
	if (minute > 59 || (period ? hour < 1 || hour > 12 : hour > 23)) return;
	return minute + 60 * (period ? hour % 12 + (period === "pm" ? 12 : 0) : hour);
}
function axis(props) {
	const minutes = clockMinutes(props.time());
	const lead = (minutes ?? 0) % 30;
	const span = props.compact() ? 60 : 90;
	const percent = (value) => `${100 * value / span}%`;
	function tick(offset) {
		if (minutes === void 0) return offset === 0 ? props.time() : "";
		const value = (minutes - lead + offset) % 1440;
		return String(Math.floor(value / 60)).padStart(2, "0") + ":" + String(value % 60).padStart(2, "0");
	}
	function clip(part, floor = 0) {
		const a = part?.startOffsetMinutes, b = part?.endOffsetMinutes;
		if (!part?.title.trim() || a === void 0 || b === void 0 || !Number.isFinite(a) || !Number.isFinite(b)) return;
		const start = Math.max(floor, a + lead), end = Math.min(span, b + lead);
		if (end > start) return {
			start,
			end,
			title: part.title,
			time: part.timeSpan
		};
	}
	return {
		lead,
		span,
		percent,
		tick,
		clip
	};
}
function id(props, suffix) {
	return props.testID ? props.testID + "-" + suffix : void 0;
}
/** Place in the same width as TimelineRow. Both use the guide's time getter. */
function TimelineRuler(props) {
	const scale = computed(() => axis(props));
	return (() => {
		const __nsh_hv0 = element("view");
		bindProp(__nsh_hv0, "testID", () => props.testID);
		bindProp(__nsh_hv0, "style", () => ({
			flex: 1,
			minWidth: 0,
			height: props.theme().bodySize + 12,
			pointerEvents: "none",
			overflow: "hidden"
		}));
		const __nsh_hv3 = element("view");
		bindProp(__nsh_hv3, "testID", () => id(props, "cursor"));
		bindProp(__nsh_hv3, "style", () => ({
			position: "absolute",
			bottom: 0,
			height: 5,
			width: 5,
			borderRadius: 3,
			left: scale().percent(scale().lead),
			backgroundColor: props.theme().accent
		}));
		append(__nsh_hv0, __nsh_hv3);
		insert(__nsh_hv0, () => {
			const { span, percent, tick } = scale();
			return Array.from({ length: span / 30 }, (_, i) => (() => {
				const __nsh_hv1 = element("view");
				bindProp(__nsh_hv1, "testID", () => id(props, "tick-" + i));
				bindProp(__nsh_hv1, "style", () => ({
					position: "absolute",
					left: percent(i * 30),
					width: percent(30),
					top: 0
				}));
				const __nsh_hv2 = element("text");
				bindProp(__nsh_hv2, "style", () => ({
					...line,
					color: props.theme().text,
					fontSize: props.theme().bodySize,
					fontWeight: "600"
				}));
				insert(__nsh_hv2, () => tick(i * 30));
				append(__nsh_hv1, __nsh_hv2);
				return __nsh_hv1;
			})());
		}, __nsh_hv3);
		return __nsh_hv0;
	})();
}
/** Visual content only. The enclosing station owns selection and its accessible label. */
function TimelineRow(props) {
	const scale = computed(() => axis(props));
	const focused = computed(() => !!props.row()?.focused);
	return (() => {
		const __nsh_hv4 = element("view");
		bindProp(__nsh_hv4, "testID", () => props.testID);
		prop(__nsh_hv4, "style", {
			flex: 1,
			height: "100%",
			minWidth: 0,
			pointerEvents: "none",
			overflow: "hidden",
			justifyContent: "center"
		});
		const __nsh_hv10 = element("view");
		bindProp(__nsh_hv10, "testID", () => id(props, "cursor"));
		bindProp(__nsh_hv10, "style", () => ({
			position: "absolute",
			top: 0,
			height: 7,
			width: 2,
			left: scale().percent(scale().lead),
			backgroundColor: props.theme().accent
		}));
		append(__nsh_hv4, __nsh_hv10);
		insert(__nsh_hv4, [() => {
			const { span, percent } = scale();
			return Array.from({ length: span / 30 }, (_, i) => (() => {
				const __nsh_hv5 = element("view");
				bindProp(__nsh_hv5, "style", () => ({
					position: "absolute",
					top: 0,
					bottom: 0,
					width: 1,
					left: percent(30 * i),
					backgroundColor: props.theme().border
				}));
				return __nsh_hv5;
			})());
		}, () => {
			const row = props.row();
			if (!row) return null;
			const { clip, percent } = scale();
			const current = row.state === "title" ? clip(row) : void 0;
			const untimed = row.state === "title" && row.startOffsetMinutes === void 0 && row.endOffsetMinutes === void 0 && row.title.trim();
			const next = clip(row.next, current?.end);
			function cell(kind, part) {
				if (!part) return null;
				const duration = part.end - part.start;
				const selected = () => kind === "current" && focused();
				return (() => {
					const __nsh_hv6 = element("view");
					bindProp(__nsh_hv6, "testID", () => id(props, kind));
					bindProp(__nsh_hv6, "style", () => ({
						position: "absolute",
						top: 3,
						bottom: 3,
						left: percent(part.start),
						width: percent(duration),
						overflow: "hidden",
						justifyContent: "center",
						backgroundColor: selected() ? props.theme().accent : props.theme().surface,
						borderLeftWidth: 1,
						borderColor: props.theme().border
					}));
					insert(__nsh_hv6, [() => duration >= 8 ? (() => {
						const __nsh_hv7 = element("text");
						bindProp(__nsh_hv7, "style", () => ({
							...line,
							marginHorizontal: props.theme().gap,
							color: selected() ? props.theme().onAccent : props.theme().text,
							fontSize: props.theme().bodySize,
							fontWeight: "600"
						}));
						insert(__nsh_hv7, () => part.title);
						return __nsh_hv7;
					})() : null, () => duration >= 15 && !props.compact() && part.time ? (() => {
						const __nsh_hv8 = element("text");
						bindProp(__nsh_hv8, "style", () => ({
							...line,
							marginHorizontal: props.theme().gap,
							color: selected() ? props.theme().onAccent : props.theme().muted,
							fontSize: props.theme().bodySize
						}));
						insert(__nsh_hv8, () => part.time);
						return __nsh_hv8;
					})() : null]);
					return __nsh_hv6;
				})();
			}
			return [
				() => cell("current", current),
				() => cell("next", next),
				() => !current && !next ? (() => {
					const __nsh_hv9 = element("text");
					bindProp(__nsh_hv9, "style", () => ({
						...line,
						marginHorizontal: props.theme().gap,
						fontSize: props.theme().bodySize,
						color: props.theme().muted
					}));
					insert(__nsh_hv9, untimed || "Schedule unavailable");
					return __nsh_hv9;
				})() : null
			];
		}], __nsh_hv10);
		return __nsh_hv4;
	})();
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
const gInk = "#090C13";
const gSurface = "#192334";
const gText = "#FFFFFF";
const gMuted = "#B7C2D2";
const gLive = "#FF4D5E";
const extensionTheme = {
	background: gInk,
	text: gText,
	muted: gMuted,
	accent: "#68EFCB"
};
function gJoin(parts, separator = "  ·  ") {
	return parts.filter(Boolean).join(separator);
}
function gReveal(focused, vertical = "nearest") {
	if (!focused) return {};
	let node = null;
	return {
		ref: (current) => {
			node = current;
		},
		onLayout: () => {
			node?.reveal({
				horizontal: "nearest",
				vertical,
				animated: false
			});
			node = null;
		}
	};
}
function gPill(id, label, run, state, name = label, keys) {
	if (!label) return null;
	const { focused = false, selected = false, destructive = false } = state ?? {};
	const white = focused || selected;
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
		bindProp(__nsh_hv0, "hoverStyle", () => ({ opacity: keys?.() ? 1 : .82 }));
		prop(__nsh_hv0, "activeStyle", { opacity: .65 });
		prop(__nsh_hv0, "onPress", run);
		((__nsh_ho, __nsh_hk) => ref(__nsh_ho[__nsh_hk], __nsh_hv0) || (__nsh_ho[__nsh_hk] = __nsh_hv0))(reveal, "ref");
		bindProp(__nsh_hv0, "onLayout", () => reveal.onLayout);
		prop(__nsh_hv0, "style", {
			minHeight: 44,
			minWidth: 44,
			maxWidth: 260,
			flexShrink: 0,
			paddingHorizontal: 13,
			borderRadius: 22,
			alignItems: "center",
			justifyContent: "center",
			backgroundColor: white ? "#68EFCB" : gSurface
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
function gLine(text, size = 13, color = gMuted) {
	return text ? (() => {
		const __nsh_hv2 = element("text");
		prop(__nsh_hv2, "style", {
			color,
			fontSize: size,
			numberOfLines: 1,
			textOverflow: "ellipsis"
		});
		insert(__nsh_hv2, text);
		return __nsh_hv2;
	})() : null;
}
const gTimeTheme = {
	...extensionTheme,
	onAccent: gInk,
	surface: "#1A283C",
	border: "#31445F",
	hover: gSurface,
	pressed: gSurface,
	danger: gLive,
	radius: 10,
	gap: 10,
	inset: 24,
	bodySize: 15,
	titleSize: 24,
	target: 44,
	motionMs: 0
};
const gQuietTheme = {
	...gTimeTheme,
	accent: "transparent"
};
const gTime = (focused) => focused ? gTimeTheme : gQuietTheme;
const gSpan = (wide) => wide ? 90 : 60;
const gMenuWidth = 44;
const gGap = 5;
const gStation = (wide) => wide ? 142 : 74;
const isTouch = () => platform.idiom === "phone" || platform.idiom === "pad";
function gNowAt(time, wide) {
	const label = /^(\d{1,2}):(\d{2})\s*(am|pm)?$/i.exec(time.trim());
	if (!label) return;
	const [, hour, minute, half] = label;
	const cursor = Number(minute) + 60 * (half ? Number(hour) % 12 + (/pm/i.test(half) ? 12 : 0) : Number(hour));
	const now = /* @__PURE__ */ new Date();
	const at = now.getHours() * 60 + now.getMinutes() - cursor + cursor % 30;
	return at >= 0 && at < gSpan(wide) ? `${100 * at / gSpan(wide)}%` : void 0;
}
function gNowLine(time, wide) {
	const at = computed(() => gNowAt(time(), wide));
	return (() => {
		const __nsh_hv3 = element("view");
		prop(__nsh_hv3, "accessible", false);
		bindProp(__nsh_hv3, "style", () => ({
			position: "absolute",
			left: gStation(wide) + gGap,
			right: 49,
			top: 0,
			bottom: 0,
			pointerEvents: "none"
		}));
		insert(__nsh_hv3, () => at() ? (() => {
			const __nsh_hv4 = element("view");
			prop(__nsh_hv4, "testID", "cinema-now");
			bindProp(__nsh_hv4, "style", () => ({
				position: "absolute",
				left: at(),
				top: 0,
				bottom: 0,
				width: 2,
				backgroundColor: gLive
			}));
			return __nsh_hv4;
		})() : null);
		return __nsh_hv3;
	})();
}
function gRuler(read, wide, width) {
	const time = () => read().time;
	const actions = computed(() => [...read().earlier ? [{
		name: "earlier",
		label: "Earlier"
	}] : [], ...read().later ? [{
		name: "later",
		label: "Later"
	}] : []]);
	return (() => {
		const __nsh_hv5 = element("view");
		prop(__nsh_hv5, "style", {
			flexDirection: "row",
			height: 28,
			flexShrink: 0,
			gap: gGap,
			alignItems: "center"
		});
		const __nsh_hv6 = element("view");
		bindProp(__nsh_hv6, "style", () => ({ width: gStation(wide) }));
		insert(__nsh_hv6, () => gLine("Channel", 13));
		const __nsh_hv7 = element("view");
		prop(__nsh_hv7, "accessible", true);
		bindProp(__nsh_hv7, "accessibilityLabel", () => "Guide time " + time());
		bindProp(__nsh_hv7, "accessibilityActions", () => actions());
		prop(__nsh_hv7, "onAccessibilityAction", (e) => (e.actionName === "later" ? read().later : read().earlier)?.());
		prop(__nsh_hv7, "onLayout", (e) => width?.(e.bounds.size.width));
		prop(__nsh_hv7, "style", {
			flex: 1,
			minWidth: 0
		});
		insert(__nsh_hv7, component(TimelineRuler, {
			theme: () => gTime(false),
			time,
			compact: () => !wide,
			testID: "cinema-ruler"
		}));
		const __nsh_hv8 = element("view");
		prop(__nsh_hv8, "style", { width: gMenuWidth });
		append(__nsh_hv5, __nsh_hv6);
		append(__nsh_hv5, __nsh_hv7);
		append(__nsh_hv5, __nsh_hv8);
		return __nsh_hv5;
	})();
}
function gNavigation(f, wide, home) {
	const rows = f.navigation ?? [];
	return (() => {
		const __nsh_hv9 = element("view");
		prop(__nsh_hv9, "style", {
			flexDirection: "row",
			height: 58,
			flexShrink: 0,
			alignItems: "center",
			gap: 8,
			paddingHorizontal: wide ? 24 : 10
		});
		const __nsh_hv10 = element("scroll");
		prop(__nsh_hv10, "testID", "cinema-top-navigation");
		prop(__nsh_hv10, "horizontal", true);
		prop(__nsh_hv10, "style", {
			flex: 1,
			height: 54
		});
		prop(__nsh_hv10, "contentStyle", {
			flexDirection: "row",
			gap: 8,
			alignItems: "center"
		});
		insert(__nsh_hv10, () => rows.map((item, i) => gPill("cinema-nav-" + i, item.label, item.selected ? f.compact ? f.now.run : f.toggleLayout : item.run, { selected: !!f.compact && item.selected })));
		append(__nsh_hv9, __nsh_hv10);
		insert(__nsh_hv9, () => gPill(f.compact ? "cinema-home-open" : "cinema-home-reset", "Home", home, { selected: !f.compact }), __nsh_hv10);
		return __nsh_hv9;
	})();
}
function gLogo(row, width, height) {
	return (() => {
		const __nsh_hv11 = element("view");
		prop(__nsh_hv11, "style", {
			width,
			height,
			flexShrink: 0,
			overflow: "hidden",
			borderRadius: 10,
			alignItems: "center",
			justifyContent: "center",
			backgroundColor: "#1B2B42",
			paddingHorizontal: 4
		});
		const __nsh_hv12 = element("view");
		bindProp(__nsh_hv12, "style", () => ({
			width: width - 8,
			height: Math.max(18, height - 23),
			overflow: "hidden",
			borderRadius: 6,
			pointerEvents: "none"
		}));
		insert(__nsh_hv12, () => row.logo?.());
		const __nsh_hv13 = element("text");
		prop(__nsh_hv13, "style", {
			color: gText,
			textAlign: "center",
			fontSize: width < 96 ? 11 : 13,
			fontWeight: "700",
			numberOfLines: 1,
			textOverflow: "ellipsis"
		});
		insert(__nsh_hv13, () => row.channel);
		append(__nsh_hv11, __nsh_hv12);
		append(__nsh_hv11, __nsh_hv13);
		insert(__nsh_hv11, () => row.playing ? (() => {
			const __nsh_hv14 = element("view");
			prop(__nsh_hv14, "style", {
				position: "absolute",
				top: 2,
				right: 2,
				backgroundColor: "#68EFCB",
				borderRadius: 8,
				paddingHorizontal: 6
			});
			insert(__nsh_hv14, () => gLine("▶", 12, gInk));
			return __nsh_hv14;
		})() : null);
		return __nsh_hv11;
	})();
}
function gListing(row) {
	return row?.state === "title" && row.title ? row : {
		title: "",
		timeSpan: "",
		live: false
	};
}
const panned = {
	x: 0,
	y: 0,
	moved: false
};
const panWatch = () => !isTouch() ? {} : {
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
const gRowHeight = (wide) => wide || windowSize().height < 480 ? 66 : 76;
const gFocusLine = () => windowSize().height >= 345;
function homeFrame(wide) {
	const height = windowSize().height, pitch = gRowHeight(wide) + 8;
	const room = height - 166;
	const spare = room - 3 * pitch - 8;
	const full = wide ? Math.max(260, Math.min(380, height * .32)) : 214;
	const least = wide ? 196 : 172, small = 122, shelf = wide ? 156 : 140;
	if (spare - shelf - 8 >= least) return {
		hero: Math.min(full, spare - shelf - 8),
		shelf,
		detail: true
	};
	if (spare >= least) return {
		hero: Math.min(full, spare),
		shelf: 0,
		detail: true
	};
	if (room - small - 8 >= 2.4 * pitch) return {
		hero: small,
		shelf: 0,
		detail: false
	};
	return {
		hero: 0,
		shelf: 0,
		detail: false
	};
}
function gFilledRow(wide, compact) {
	const base = gRowHeight(wide), height = windowSize().height;
	const { hero, shelf } = homeFrame(wide);
	const page = compact ? height - 194 : height - 166 - (hero ? hero + 8 : 28) - (shelf ? shelf + 8 : 0);
	return Math.max(base, Math.floor(page / (isTouch() ? 8 : 9)) - 8);
}
function gBand(row, index, wide, keys, time, h) {
	const reveal = gReveal((keys || !isTouch()) && row.focused, "end");
	const title = (row.favorite ? "★ " : "") + row.channel;
	const listing = gListing(row);
	return (() => {
		const __nsh_hv15 = element("view");
		prop(__nsh_hv15, "testID", "guide-row");
		((__nsh_ho, __nsh_hk) => ref(__nsh_ho[__nsh_hk], __nsh_hv15) || (__nsh_ho[__nsh_hk] = __nsh_hv15))(reveal, "ref");
		bindProp(__nsh_hv15, "onLayout", () => reveal.onLayout);
		prop(__nsh_hv15, "style", {
			flexDirection: "row",
			gap: gGap,
			height: h,
			flexShrink: 0,
			alignItems: "stretch"
		});
		const __nsh_hv16 = element("view");
		prop(__nsh_hv16, "testID", "cinema-guide-" + index);
		prop(__nsh_hv16, "accessible", true);
		bindProp(__nsh_hv16, "role", () => row.select ? "button" : void 0);
		prop(__nsh_hv16, "hoverStyle", { opacity: .86 });
		prop(__nsh_hv16, "activeStyle", { opacity: .67 });
		bindProp(__nsh_hv16, "onPress", () => unlessPanned(row.select));
		bindProp(__nsh_hv16, "onLongPress", () => unlessPanned(row.menu));
		bindProp(__nsh_hv16, "onContextMenu", () => row.menu);
		bindProp(__nsh_hv16, "accessibilityLabel", () => gJoin([
			title,
			listing.title,
			listing.timeSpan,
			row.playing ? "Playing" : ""
		]));
		prop(__nsh_hv16, "style", {
			flexDirection: "row",
			gap: gGap,
			flex: 1,
			minWidth: 0
		});
		insert(__nsh_hv16, [() => gLogo(row, gStation(wide), h), component(TimelineRow, {
			theme: () => gTime(row.focused),
			time: () => time,
			compact: () => !wide,
			row: () => row,
			testID: "cinema-track-" + index
		})]);
		const __nsh_hv17 = element("view");
		prop(__nsh_hv17, "style", {
			width: gMenuWidth,
			justifyContent: "center"
		});
		insert(__nsh_hv17, () => gStep("cinema-guide-" + index + "-menu", "•••", unlessPanned(row.menu), "Options for " + title));
		append(__nsh_hv15, __nsh_hv16);
		append(__nsh_hv15, __nsh_hv17);
		return __nsh_hv15;
	})();
}
function gBands(f, wide) {
	return (() => {
		const __nsh_hv18 = element("view");
		spread(__nsh_hv18, panWatch());
		prop(__nsh_hv18, "style", {
			gap: 8,
			flexShrink: 0
		});
		insert(__nsh_hv18, [() => f.rows.map((row, index) => gBand(row, index, wide, f.keys, f.time, gFilledRow(wide, !!f.compact))), () => gNowLine(() => f.time, wide)]);
		return __nsh_hv18;
	})();
}
const guideReturn = "direct";
const guideLayout = "backdrop";
function gShelf(first, wide, read) {
	const h = wide ? 110 : 94;
	let shelf = null;
	const touch = platform.idiom === "phone" || platform.idiom === "pad";
	const follow = (f) => !touch || f.keys || f === first;
	if (read) effect(() => {
		if (follow(read())) shelf?.scrollTo({
			x: 0,
			animated: false
		});
	});
	const cards = () => {
		const f = read ? read() : first;
		return f.rows.map((row, i) => {
			const reveal = gReveal(row.focused && follow(f));
			const w = wide ? 202 : 152;
			const listing = gListing(row);
			return (() => {
				const __nsh_hv19 = element("view");
				((__nsh_ho, __nsh_hk) => ref(__nsh_ho[__nsh_hk], __nsh_hv19) || (__nsh_ho[__nsh_hk] = __nsh_hv19))(reveal, "ref");
				bindProp(__nsh_hv19, "onLayout", () => reveal.onLayout);
				prop(__nsh_hv19, "testID", "cinema-channel-" + i);
				prop(__nsh_hv19, "accessible", true);
				bindProp(__nsh_hv19, "role", () => row.select ? "button" : void 0);
				bindProp(__nsh_hv19, "accessibilityLabel", () => gJoin([row.channel, listing.title]));
				prop(__nsh_hv19, "hoverStyle", { opacity: .86 });
				prop(__nsh_hv19, "activeStyle", { opacity: .67 });
				bindProp(__nsh_hv19, "onPress", () => unlessPanned(row.select));
				bindProp(__nsh_hv19, "onLongPress", () => unlessPanned(row.menu));
				bindProp(__nsh_hv19, "onContextMenu", () => row.menu);
				bindProp(__nsh_hv19, "style", () => ({
					width: w,
					height: h,
					overflow: "hidden",
					borderRadius: 14,
					backgroundColor: "#151E30",
					borderWidth: 2,
					borderColor: row.focused ? "#68EFCB" : "#223149"
				}));
				const __nsh_hv20 = element("view");
				prop(__nsh_hv20, "style", {
					paddingHorizontal: 12,
					height: 34,
					justifyContent: "center"
				});
				insert(__nsh_hv20, () => gLine(listing.title, 14, "#F0F5FD"));
				append(__nsh_hv19, __nsh_hv20);
				insert(__nsh_hv19, () => gLogo(row, w - 4, h - 38), __nsh_hv20);
				return __nsh_hv19;
			})();
		});
	};
	return (() => {
		const __nsh_hv21 = element("scroll");
		prop(__nsh_hv21, "ref", (node) => {
			shelf = node;
		});
		prop(__nsh_hv21, "horizontal", true);
		prop(__nsh_hv21, "style", {
			height: h + 6,
			flexShrink: 0
		});
		prop(__nsh_hv21, "contentStyle", {
			flexDirection: "row",
			gap: 10
		});
		insert(__nsh_hv21, cards);
		return __nsh_hv21;
	})();
}
function gToolPills(f) {
	const current = f.rows.find((row) => row.focused);
	const { preview } = f;
	const canOpen = preview.playing && preview.open;
	return [
		gPill("cinema-guide-groups", f.columnsOpen ? "Close groups" : "Groups  ▾", f.columnsOpen ? f.closeColumns : f.groups.run, { selected: f.columnsOpen }),
		gControl("cinema-guide-now", f.now, "Now"),
		f.compact && canOpen ? gPill("cinema-guide-preview", "Return to player", preview.open, { selected: preview.focused }) : null,
		f.allChannels ? gControl("cinema-schedule-all", f.allChannels, "All channels") : null,
		f.favorites ? gControl("cinema-home-favorites", f.favorites, "Favorites") : null,
		!current ? gControl("cinema-guide-menu", f.menu, "Menu") : null
	];
}
function gStrip(...parts) {
	return (() => {
		const __nsh_hv22 = element("view");
		spread(__nsh_hv22, panWatch());
		prop(__nsh_hv22, "style", {
			height: 54,
			flexShrink: 0
		});
		const __nsh_hv23 = element("scroll");
		prop(__nsh_hv23, "horizontal", true);
		prop(__nsh_hv23, "style", { height: 54 });
		prop(__nsh_hv23, "contentStyle", {
			flexDirection: "row",
			alignItems: "center",
			gap: 7
		});
		insert(__nsh_hv23, parts);
		append(__nsh_hv22, __nsh_hv23);
		return __nsh_hv22;
	})();
}
function gHeadline(f, size) {
	const current = f.rows.find((row) => row.focused), listing = gListing(current);
	return (() => {
		const __nsh_hv24 = element("view");
		prop(__nsh_hv24, "testID", "cinema-home-focus");
		prop(__nsh_hv24, "style", { gap: 8 });
		const __nsh_hv25 = element("view");
		prop(__nsh_hv25, "style", {
			flexDirection: "row",
			height: 24,
			alignItems: "center",
			gap: 10,
			overflow: "hidden"
		});
		const __nsh_hv26 = element("view");
		prop(__nsh_hv26, "style", {
			flex: 1,
			minWidth: 0
		});
		insert(__nsh_hv26, () => gLine(listing.title ? current?.channel || f.channel : "", 15, gText));
		const __nsh_hv27 = element("view");
		insert(__nsh_hv27, () => gLine(listing.timeSpan, 14, gMuted));
		append(__nsh_hv25, __nsh_hv26);
		append(__nsh_hv25, __nsh_hv27);
		insert(__nsh_hv25, () => gLine(listing.live ? "LIVE" : "ON THE GUIDE", 13, "#68EFCB"), __nsh_hv26);
		const __nsh_hv28 = element("text");
		prop(__nsh_hv28, "style", {
			color: gText,
			height: size > 26 ? 60 : 36,
			fontSize: size,
			fontWeight: "800",
			numberOfLines: 1,
			textOverflow: "ellipsis"
		});
		insert(__nsh_hv28, () => listing.title || current?.channel || f.channel || f.groups.label);
		append(__nsh_hv24, __nsh_hv25);
		append(__nsh_hv24, __nsh_hv28);
		return __nsh_hv24;
	})();
}
function gFocus(f) {
	const row = f.rows.find((r) => r.focused), listing = gListing(row);
	return row ? gJoin([
		row.channel,
		listing.live ? "LIVE" : "",
		listing.title,
		listing.timeSpan
	]) : "";
}
const gFocusText = (text) => (() => {
	const __nsh_hv29 = element("text");
	prop(__nsh_hv29, "testID", "cinema-focus");
	prop(__nsh_hv29, "style", {
		height: 20,
		flexShrink: 0,
		fontSize: 15,
		color: gText,
		numberOfLines: 1,
		textOverflow: "ellipsis"
	});
	insert(__nsh_hv29, text);
	return __nsh_hv29;
})();
const rowKey = (row) => {
	const key = row.rowKey;
	return typeof key === "string" ? key : void 0;
};
const hitArea = {
	position: "absolute",
	left: 0,
	right: 0,
	top: 0,
	bottom: 0
};
const pillArea = {
	...hitArea,
	borderRadius: 22
};
function mountedBand(item, index, wide, height, cursor, keys, follow, logo) {
	const row = () => item().row;
	const focused = computed(() => !!row()?.focused);
	const channel = computed(() => row()?.channel ?? "");
	const playing = computed(() => !!row()?.playing);
	const width = gStation(wide);
	const h = height;
	const shown = computed(() => {
		const r = row();
		return r && r.focused && isTouch() && !keys() ? {
			...r,
			focused: false
		} : r;
	});
	let node = null;
	const reveal = () => {
		if (!focused() || !follow()) return;
		node?.reveal({
			horizontal: "nearest",
			vertical: "end",
			animated: false
		});
	};
	effect(() => {
		if (focused()) cursor();
		reveal();
	});
	const target = (offer) => {
		const item = offer.row;
		const title = (item.favorite ? "★ " : "") + item.channel;
		const program = gListing(item);
		const { select, menu } = item;
		const role = select ? "button" : void 0;
		const name = gJoin([
			title,
			program.title,
			program.timeSpan,
			item.playing ? "Playing" : ""
		]);
		return (() => {
			const __nsh_hv30 = element("view");
			prop(__nsh_hv30, "accessible", true);
			prop(__nsh_hv30, "role", role);
			prop(__nsh_hv30, "accessibilityLabel", name);
			bindProp(__nsh_hv30, "onPress", () => unlessPanned(select));
			bindProp(__nsh_hv30, "onLongPress", () => unlessPanned(menu));
			prop(__nsh_hv30, "onContextMenu", menu);
			prop(__nsh_hv30, "style", hitArea);
			return __nsh_hv30;
		})();
	};
	const menu = (offer) => {
		const item = offer.row;
		if (!item.menu) return null;
		const title = (item.favorite ? "★ " : "") + item.channel;
		const id = "cinema-guide-" + offer.index + "-menu";
		const run = unlessPanned(item.menu);
		return (() => {
			const __nsh_hv31 = element("view");
			prop(__nsh_hv31, "testID", id);
			prop(__nsh_hv31, "accessible", true);
			prop(__nsh_hv31, "role", "button");
			prop(__nsh_hv31, "accessibilityLabel", "Options for " + title);
			prop(__nsh_hv31, "accessibilityState", {
				disabled: false,
				selected: false
			});
			prop(__nsh_hv31, "onPress", run);
			prop(__nsh_hv31, "style", pillArea);
			return __nsh_hv31;
		})();
	};
	const hasMenu = computed(() => !!row()?.menu);
	return (() => {
		const __nsh_hv32 = element("view");
		prop(__nsh_hv32, "testID", "guide-row");
		prop(__nsh_hv32, "ref", (v) => {
			node = v;
		});
		prop(__nsh_hv32, "onLayout", reveal);
		bindProp(__nsh_hv32, "style", () => ({
			flexDirection: "row",
			gap: gGap,
			height: h(),
			flexShrink: 0,
			alignItems: "stretch"
		}));
		const __nsh_hv33 = element("view");
		bindProp(__nsh_hv33, "testID", () => "cinema-guide-" + index());
		prop(__nsh_hv33, "hoverStyle", { opacity: .86 });
		prop(__nsh_hv33, "activeStyle", { opacity: .67 });
		prop(__nsh_hv33, "style", {
			flexDirection: "row",
			gap: gGap,
			flex: 1,
			minWidth: 0
		});
		const __nsh_hv34 = element("view");
		prop(__nsh_hv34, "accessible", false);
		bindProp(__nsh_hv34, "style", () => ({
			width,
			height: h(),
			flexShrink: 0,
			overflow: "hidden",
			borderRadius: 10,
			alignItems: "center",
			justifyContent: "center",
			backgroundColor: "#1B2B42",
			paddingHorizontal: 4,
			pointerEvents: "none"
		}));
		const __nsh_hv35 = element("view");
		bindProp(__nsh_hv35, "style", () => ({
			width: width - 8,
			height: Math.max(18, h() - 23),
			overflow: "hidden",
			borderRadius: 6,
			pointerEvents: "none"
		}));
		insert(__nsh_hv35, () => logo ? logo(() => {
			const r = row();
			return r && (hostRow.get(r) ?? r);
		}) : row()?.logo?.());
		const __nsh_hv36 = element("text");
		prop(__nsh_hv36, "style", {
			color: gText,
			textAlign: "center",
			fontSize: width < 96 ? 11 : 13,
			fontWeight: "700",
			numberOfLines: 1,
			textOverflow: "ellipsis"
		});
		insert(__nsh_hv36, () => channel());
		append(__nsh_hv34, __nsh_hv35);
		append(__nsh_hv34, __nsh_hv36);
		insert(__nsh_hv34, () => playing() ? (() => {
			const __nsh_hv37 = element("view");
			prop(__nsh_hv37, "style", {
				position: "absolute",
				top: 2,
				right: 2,
				backgroundColor: "#68EFCB",
				borderRadius: 8,
				paddingHorizontal: 6
			});
			insert(__nsh_hv37, () => gLine("▶", 12, gInk));
			return __nsh_hv37;
		})() : null);
		append(__nsh_hv33, __nsh_hv34);
		insert(__nsh_hv33, [component(TimelineRow, {
			theme: () => gTime(!!shown()?.focused),
			time: cursor,
			compact: () => !wide,
			row: shown,
			get testID() {
				return "cinema-track-" + index();
			}
		}), each(() => [item()], (p) => target(p()), (p) => p.offer)]);
		const __nsh_hv38 = element("view");
		prop(__nsh_hv38, "style", {
			width: gMenuWidth,
			justifyContent: "center"
		});
		insert(__nsh_hv38, () => hasMenu() ? (() => {
			const __nsh_hv39 = element("view");
			bindProp(__nsh_hv39, "hoverStyle", () => ({ opacity: keys() ? 1 : .82 }));
			prop(__nsh_hv39, "activeStyle", { opacity: .65 });
			prop(__nsh_hv39, "style", {
				minHeight: 44,
				minWidth: 44,
				maxWidth: 260,
				flexShrink: 0,
				paddingHorizontal: 13,
				borderRadius: 22,
				alignItems: "center",
				justifyContent: "center",
				backgroundColor: gSurface
			});
			const __nsh_hv40 = element("text");
			prop(__nsh_hv40, "accessibilityElementsHidden", true);
			prop(__nsh_hv40, "style", {
				pointerEvents: "none",
				color: gText,
				fontSize: 15,
				fontWeight: "600",
				numberOfLines: 1,
				textOverflow: "ellipsis"
			});
			const __nsh_hv41 = text("•••");
			append(__nsh_hv40, __nsh_hv41);
			append(__nsh_hv39, __nsh_hv40);
			insert(__nsh_hv39, each(() => [item()], (p) => menu(p()), (p) => p.offer));
			return __nsh_hv39;
		})() : null);
		append(__nsh_hv32, __nsh_hv33);
		append(__nsh_hv32, __nsh_hv38);
		return __nsh_hv32;
	})();
}
function chromePill(id, label, run, state, name = label) {
	const { focused = false, selected = false, destructive = false } = state ?? {};
	const white = focused || selected;
	return {
		id,
		label,
		run,
		name,
		focused,
		selected,
		background: white ? "#68EFCB" : gSurface,
		color: white ? gInk : destructive ? gLive : run ? gText : gMuted
	};
}
function chromeList(stamps, keys, project) {
	const slots = computed(() => {
		const { key, frame } = stamps()[0];
		return project(frame).filter((p) => !!p?.label).map((p) => ({
			...p,
			key
		}));
	});
	return each(() => slots(), (slot) => {
		const label = computed(() => slot().label);
		const color = computed(() => slot().color);
		const background = computed(() => slot().background);
		const hit = (p) => {
			const reveal = gReveal(p.focused);
			const { id, name, run, selected, route, key } = p;
			const state = {
				disabled: !run,
				selected
			};
			const press = run ? () => {
				if (route || stamps()[0]?.key === key) run();
			} : void 0;
			const onLayout = reveal.onLayout;
			return (() => {
				const __nsh_hv42 = element("view");
				prop(__nsh_hv42, "testID", id);
				prop(__nsh_hv42, "accessible", true);
				prop(__nsh_hv42, "role", "button");
				prop(__nsh_hv42, "accessibilityLabel", name);
				prop(__nsh_hv42, "accessibilityState", state);
				((__nsh_ho, __nsh_hk) => ref(__nsh_ho[__nsh_hk], __nsh_hv42) || (__nsh_ho[__nsh_hk] = __nsh_hv42))(reveal, "ref");
				prop(__nsh_hv42, "onLayout", onLayout);
				prop(__nsh_hv42, "onPress", press);
				prop(__nsh_hv42, "style", pillArea);
				return __nsh_hv42;
			})();
		};
		return (() => {
			const __nsh_hv43 = element("view");
			bindProp(__nsh_hv43, "hoverStyle", () => ({ opacity: keys() ? 1 : .82 }));
			prop(__nsh_hv43, "activeStyle", { opacity: .65 });
			bindProp(__nsh_hv43, "style", () => ({
				minHeight: 44,
				minWidth: 44,
				maxWidth: 260,
				flexShrink: 0,
				paddingHorizontal: 13,
				borderRadius: 22,
				alignItems: "center",
				justifyContent: "center",
				backgroundColor: background()
			}));
			const __nsh_hv44 = element("text");
			prop(__nsh_hv44, "accessibilityElementsHidden", true);
			bindProp(__nsh_hv44, "style", () => ({
				pointerEvents: "none",
				color: color(),
				fontSize: 15,
				fontWeight: "600",
				numberOfLines: 1,
				textOverflow: "ellipsis"
			}));
			insert(__nsh_hv44, () => label());
			append(__nsh_hv43, __nsh_hv44);
			insert(__nsh_hv43, each(() => [slot()], (p) => untracked(() => hit(p())), (p) => p.route ?? p.key));
			return __nsh_hv43;
		})();
	}, (p) => p.id);
}
function chromeTools(f) {
	const gPill = chromePill;
	const gControl = (id, c, fallback) => chromePill(id, c.label || (c.run ? fallback : ""), c.run, c);
	const current = f.rows.find((row) => row.focused);
	const { preview } = f;
	const canOpen = preview.playing && preview.open;
	return [
		gPill("cinema-guide-groups", f.columnsOpen ? "Close groups" : "Groups  ▾", f.columnsOpen ? f.closeColumns : f.groups.run, { selected: f.columnsOpen }),
		gControl("cinema-guide-now", f.now, "Now"),
		f.compact && canOpen ? gPill("cinema-guide-preview", "Return to player", preview.open, { selected: preview.focused }) : null,
		f.allChannels ? gControl("cinema-schedule-all", f.allChannels, "All channels") : null,
		f.favorites ? gControl("cinema-home-favorites", f.favorites, "Favorites") : null,
		!current ? gControl("cinema-guide-menu", f.menu, "Menu") : null
	];
}
const RUNWAY = 50;
const MIDDLE = 4;
const WINDOW = 9;
function touchRows(read, pitch, page, spot) {
	let y = 0, view = 0, top = 0, way = 0, before = 0;
	let held = /* @__PURE__ */ new Map();
	let spent;
	let exact = false;
	let landing;
	const place = (f) => f.rows.findIndex((row) => row.focused);
	const atStart = (f) => !f.rowUp || f.rows.length === WINDOW && place(f) < MIDDLE;
	const names = (f) => {
		const all = f.rows.map((row) => rowKey(row) || "name " + row.channel);
		return new Map(all.flatMap((name, index) => all.indexOf(name) === all.lastIndexOf(name) ? [[String(name), index]] : []));
	};
	const go = (to) => {
		y = Math.max(0, to);
		page()?.scrollTo({
			y,
			animated: false
		});
		if (landing !== void 0) cancelAnimationFrame(landing);
		landing = requestAnimationFrame(() => {
			landing = void 0;
			page()?.scrollTo({
				y,
				animated: false
			});
		});
	};
	cleanup(() => {
		if (landing !== void 0) cancelAnimationFrame(landing);
	});
	const first = untracked(read);
	exact = atStart(first);
	before = isTouch() && !atStart(first) ? RUNWAY : 0;
	held = names(first);
	let drawn = untracked(pitch);
	const start = { y: (before + untracked(() => spot?.at?.(first) ?? 0)) * drawn };
	y = start.y;
	if (spot) spot.at = (f) => {
		const [name] = names(f).keys();
		return !isTouch() || f.keys || name === void 0 || held.get(name) !== 0 ? 0 : Math.max(0, y / drawn - before);
	};
	const runway = signal(before);
	effect(() => {
		const now = pitch();
		if (now === drawn) return;
		const to = y / drawn * now;
		drawn = now;
		if (isTouch()) go(to);
	});
	effect(() => {
		const f = read(), next = names(f);
		if (!isTouch() || !f.rows.length) return;
		const kept = [...next.keys()].find((name) => held.has(name));
		let to = kept === void 0 ? NaN : before + held.get(kept) - next.get(kept);
		held = next;
		if (Number.isNaN(to)) {
			exact = atStart(f);
			to = !exact ? RUNWAY : 0;
			way = 0;
			before = to;
			runway.set(to);
			go(to * pitch());
			return;
		}
		let moved = 0;
		if (atStart(f)) {
			moved = -to;
			exact = true;
		} else if (!exact && to < 1) moved = RUNWAY;
		before = to + moved;
		runway.set(before);
		if (moved) go(y + moved * pitch());
		follow();
	});
	function follow() {
		const f = untracked(read), at = place(f);
		if (!isTouch() || !way || !view || at < 0 || f === spent || f.keys || f.covered || behindDrawer(f)) return;
		let steps = Math.floor((y + view / 2 - top) / untracked(pitch)) - before - at;
		steps = Math.max(-9, Math.min(WINDOW, steps));
		if (steps * way <= 0) return;
		spent = f;
		if (f.wheelRows) f.wheelRows(steps);
		else (steps > 0 ? f.rowDown : f.rowUp)?.();
	}
	return {
		start,
		before: () => runway() * pitch(),
		after: () => {
			const f = read(), at = place(f);
			return isTouch() && f.rowDown && f.rows.length - at > MIDDLE ? 5 * pitch() : 0;
		},
		onLayout: (offset) => {
			top = offset;
		},
		onScroll: (e) => {
			view = e.size.height;
			if (landing !== void 0) return;
			way = Math.sign(e.offset.y - y) || way;
			y = e.offset.y;
			follow();
		}
	};
}
function timeDrag(read, half) {
	if (!isTouch()) return {};
	let from;
	let spent;
	const end = () => {
		from = void 0;
	};
	return {
		panActivation: {
			activeOffsetX: 12,
			failOffsetY: 12
		},
		onResponderGrant: (e) => {
			from = e.pageX;
		},
		onResponderMove: (e) => {
			const step = half(), f = untracked(read);
			if (from === void 0 || !step || f === spent) return;
			const by = from - e.pageX;
			if (Math.abs(by) < step) return;
			const run = by > 0 ? f.later : f.earlier;
			if (!run) {
				from = e.pageX;
				return;
			}
			spent = f;
			from -= Math.sign(by) * step;
			run();
		},
		onResponderRelease: end,
		onResponderTerminate: end
	};
}
function guideRows(read, stamps, wide, height, page, spot) {
	const hook = untracked(() => read().mountedLogo);
	const logo = typeof hook === "function" ? hook : void 0;
	const keys = computed(() => read().keys);
	const time = computed(() => read().time);
	const assign = recycledKeys();
	const places = computed(() => {
		const { key, frame } = stamps()[0];
		const views = assign(frame.rows.map(rowKey));
		return frame.rows.map((row, index) => ({
			view: views[index],
			offer: key,
			index,
			row
		}));
	});
	const input = createGuideInput(read);
	const touch = touchRows(read, () => height() + 8, page, spot);
	let axis = 0;
	const follow = () => !isTouch() || keys();
	return {
		start: touch.start,
		onScroll: touch.onScroll,
		scrollable: input.scrollable,
		ruler: gRuler(read, wide, (points) => {
			axis = points;
		}),
		view: (() => {
			const __nsh_hv45 = element("view");
			prop(__nsh_hv45, "onLayout", (e) => touch.onLayout(e.bounds.origin.y));
			spread(__nsh_hv45, timeDrag(read, () => axis * 30 / gSpan(wide)));
			spread(__nsh_hv45, panWatch());
			bindProp(__nsh_hv45, "style", () => ({
				flexShrink: 0,
				paddingTop: touch.before(),
				paddingBottom: touch.after()
			}));
			const __nsh_hv46 = element("view");
			prop(__nsh_hv46, "testID", "cinema-rows");
			bindProp(__nsh_hv46, "onWheel", () => input.wheel());
			prop(__nsh_hv46, "style", {
				gap: 8,
				flexShrink: 0
			});
			insert(__nsh_hv46, [each(() => places(), (p, index) => mountedBand(p, index, wide, height, time, keys, follow, logo), (p) => p.view), () => gNowLine(time, wide)]);
			append(__nsh_hv45, __nsh_hv46);
			return __nsh_hv45;
		})()
	};
}
function mountedTimeline(read, wide) {
	let serial = 0;
	const stamps = computed(() => [{
		key: ++serial,
		frame: read()
	}]);
	const keys = computed(() => read().keys);
	const empty = computed(() => read().emptyMessage);
	const noActions = [];
	const actions = computed(() => {
		const current = stamps();
		const action = current[0].frame.emptyAction;
		return action.label || action.run ? current : noActions;
	});
	const height = computed(() => gFilledRow(wide, true));
	let page = null;
	const rows = guideRows(read, stamps, wide, height, () => page);
	const focus = computed(() => gFocus(read()));
	const home = (f) => {
		const route = f.pageRoute, run = f.toggleLayout && (route ?? f.toggleLayout);
		return [{
			...chromePill("cinema-home-open", "Home", run && (() => {
				page?.scrollTo({
					y: 0,
					animated: false
				});
				run();
			})),
			route
		}];
	};
	return (() => {
		const __nsh_hv47 = element("view");
		prop(__nsh_hv47, "testID", "cinema-guide");
		prop(__nsh_hv47, "style", {
			flex: 1,
			minHeight: 0,
			backgroundColor: gInk
		});
		const __nsh_hv48 = element("view");
		prop(__nsh_hv48, "style", {
			flexDirection: "row",
			height: 58,
			flexShrink: 0,
			alignItems: "center",
			gap: 8,
			paddingHorizontal: wide ? 24 : 10
		});
		const __nsh_hv49 = element("scroll");
		prop(__nsh_hv49, "testID", "cinema-top-navigation");
		prop(__nsh_hv49, "horizontal", true);
		prop(__nsh_hv49, "style", {
			flex: 1,
			height: 54
		});
		prop(__nsh_hv49, "contentStyle", {
			flexDirection: "row",
			gap: 8,
			alignItems: "center"
		});
		insert(__nsh_hv49, () => chromeList(stamps, keys, (f) => (f.navigation ?? []).map((item, i) => chromePill("cinema-nav-" + i, item.label, item.selected ? f.now.run : item.run, { selected: item.selected }))));
		append(__nsh_hv48, __nsh_hv49);
		insert(__nsh_hv48, () => chromeList(stamps, keys, home), __nsh_hv49);
		const __nsh_hv50 = element("view");
		bindProp(__nsh_hv50, "style", () => ({
			flex: 1,
			minHeight: 0,
			marginLeft: read().columnsWidth,
			paddingHorizontal: wide ? 24 : 10,
			paddingTop: 10,
			gap: 8
		}));
		const __nsh_hv51 = element("view");
		prop(__nsh_hv51, "style", {
			height: 54,
			flexShrink: 0
		});
		const __nsh_hv52 = element("scroll");
		prop(__nsh_hv52, "horizontal", true);
		prop(__nsh_hv52, "style", { height: 54 });
		prop(__nsh_hv52, "contentStyle", {
			flexDirection: "row",
			alignItems: "center",
			gap: 7
		});
		insert(__nsh_hv52, () => chromeList(stamps, keys, (f) => chromeTools(f)));
		append(__nsh_hv51, __nsh_hv52);
		const __nsh_hv53 = element("scroll");
		prop(__nsh_hv53, "ref", (v) => {
			page = v;
		});
		prop(__nsh_hv53, "testID", "cinema-channel-scroll");
		bindProp(__nsh_hv53, "onScroll", () => rows.onScroll);
		bindProp(__nsh_hv53, "contentOffset", () => rows.start);
		bindProp(__nsh_hv53, "scrollable", () => rows.scrollable());
		prop(__nsh_hv53, "style", {
			flex: 1,
			minHeight: 0
		});
		prop(__nsh_hv53, "contentStyle", { paddingBottom: 8 });
		const __nsh_hv55 = element("view");
		prop(__nsh_hv55, "style", { flexDirection: "row" });
		insert(__nsh_hv55, each(() => actions(), (s) => gControl("cinema-guide-empty-action", s().frame.emptyAction, "Action"), (s) => s.key));
		append(__nsh_hv53, __nsh_hv55);
		insert(__nsh_hv53, [() => rows.view, () => empty() ? (() => {
			const __nsh_hv54 = element("text");
			prop(__nsh_hv54, "style", {
				color: gText,
				fontSize: 17,
				paddingVertical: 14
			});
			insert(__nsh_hv54, () => empty());
			return __nsh_hv54;
		})() : null], __nsh_hv55);
		append(__nsh_hv50, __nsh_hv51);
		append(__nsh_hv50, __nsh_hv53);
		insert(__nsh_hv50, [() => gFocusLine() ? gFocusText(focus()) : null, () => rows.ruler], __nsh_hv53);
		append(__nsh_hv47, __nsh_hv48);
		append(__nsh_hv47, __nsh_hv50);
		return __nsh_hv47;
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
		wheelRows: void 0,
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
function guideView(f) {
	return behindDrawer(f) ? (() => {
		const __nsh_hv56 = element("view");
		prop(__nsh_hv56, "accessibilityElementsHidden", true);
		prop(__nsh_hv56, "style", {
			flex: 1,
			minHeight: 0
		});
		insert(__nsh_hv56, () => renderGuide(quietGuide(f)));
		return __nsh_hv56;
	})() : renderGuide(f);
}
function mountedGuide(live) {
	const behind = computed(() => behindDrawer(live()));
	const read = computed(() => behind() ? quietGuide(live()) : live());
	const timeline = computed(() => !!read().compact && !read().covered);
	const wide = computed(() => windowSize().width - read().columnsWidth >= 720 && windowSize().height >= 480);
	const home = computed(() => {
		const f = read();
		return !f.compact && !f.covered && f.toggleLayout ? "home/" + f.columnsWidth : "";
	});
	const spot = {};
	return (() => {
		const __nsh_hv57 = element("view");
		bindProp(__nsh_hv57, "accessibilityElementsHidden", () => behind());
		prop(__nsh_hv57, "style", {
			flex: 1,
			minHeight: 0
		});
		insert(__nsh_hv57, () => {
			if (timeline()) {
				spot.at = void 0;
				return mountedTimeline(read, wide());
			}
			if (!home()) return renderGuide(read(), spot);
			const w = wide();
			windowSize();
			return untracked(() => mountedHome(read, w, spot));
		});
		return __nsh_hv57;
	})();
}
function routeButton(read, offer, draw) {
	const run = computed(() => {
		const f = read(), offered = offer(f);
		return offered && (f.pageRoute ?? offered);
	});
	return each(() => run() ? [run()] : [], (command) => untracked(() => draw(command(), () => read().keys)), (command) => command);
}
function mountedHome(read, wide, spot) {
	const first = untracked(read);
	const { hero, shelf, detail } = homeFrame(wide);
	let page = null;
	let serial = 0;
	const rows = guideRows(read, computed(() => [{
		key: ++serial,
		frame: read()
	}]), wide, () => gFilledRow(wide, false), () => page, spot);
	const part = (draw) => () => {
		const f = read();
		return draw(f, f.rows.find((row) => row.focused));
	};
	const actions = [
		part((f, current) => [f.preview.playing && f.preview.open ? gPill("cinema-guide-preview", "Return to player", f.preview.open, { selected: f.preview.focused }) : null, current?.select ? gPill("cinema-home-play", current.live ? "Watch live" : "Open", unlessPanned(current.select), { selected: !f.preview.focused }) : null]),
		routeButton(read, (f) => f.toggleLayout, (run, keys) => gPill("cinema-home-guide", "TV Guide", run, void 0, "TV Guide", keys)),
		part((_, current) => gStep("cinema-home-options", "Options", unlessPanned(current?.menu)))
	];
	return (() => {
		const __nsh_hv58 = element("view");
		prop(__nsh_hv58, "testID", "cinema-guide");
		prop(__nsh_hv58, "style", {
			flex: 1,
			minHeight: 0,
			backgroundColor: gInk
		});
		const __nsh_hv59 = element("view");
		bindProp(__nsh_hv59, "style", () => ({
			flex: 1,
			minHeight: 0,
			marginLeft: first.columnsWidth,
			paddingHorizontal: wide ? 24 : 10,
			paddingTop: 10,
			gap: 8
		}));
		const __nsh_hv64 = element("scroll");
		prop(__nsh_hv64, "ref", (node) => {
			page = node;
		});
		prop(__nsh_hv64, "testID", "cinema-home-scroll");
		bindProp(__nsh_hv64, "onScroll", () => rows.onScroll);
		bindProp(__nsh_hv64, "contentOffset", () => rows.start);
		bindProp(__nsh_hv64, "scrollable", () => rows.scrollable());
		prop(__nsh_hv64, "style", {
			flex: 1,
			minHeight: 0
		});
		prop(__nsh_hv64, "contentStyle", { paddingBottom: 8 });
		insert(__nsh_hv64, [() => rows.view, () => part((f) => gEmpty(f))]);
		append(__nsh_hv59, __nsh_hv64);
		insert(__nsh_hv59, [
			() => hero ? (() => {
				const __nsh_hv60 = element("view");
				prop(__nsh_hv60, "testID", "cinema-live-home");
				spread(__nsh_hv60, panWatch());
				prop(__nsh_hv60, "style", {
					height: hero,
					flexShrink: 0,
					overflow: "hidden",
					borderRadius: 18,
					paddingHorizontal: wide ? 32 : 14,
					gap: 8,
					justifyContent: "center"
				});
				const __nsh_hv61 = element("view");
				prop(__nsh_hv61, "style", { height: 46 });
				const __nsh_hv62 = element("scroll");
				prop(__nsh_hv62, "horizontal", true);
				prop(__nsh_hv62, "style", { height: 46 });
				prop(__nsh_hv62, "contentStyle", {
					flexDirection: "row",
					gap: 8,
					alignItems: "center"
				});
				insert(__nsh_hv62, actions);
				append(__nsh_hv61, __nsh_hv62);
				append(__nsh_hv60, __nsh_hv61);
				insert(__nsh_hv60, () => part((f) => [
					mBackdrop(4),
					gHeadline(f, wide && detail ? 44 : 26),
					detail ? gAbout(f) : null
				]), __nsh_hv61);
				return __nsh_hv60;
			})() : gFocusLine() ? part((f) => gFocusText(gFocus(f))) : null,
			() => shelf ? (() => {
				const __nsh_hv63 = element("view");
				spread(__nsh_hv63, panWatch());
				prop(__nsh_hv63, "style", {
					height: shelf,
					flexShrink: 0,
					gap: 8,
					paddingTop: 6
				});
				insert(__nsh_hv63, [() => part((f) => gLine(gJoin([f.groups.label, f.time]), 17, gText)), () => gShelf(first, wide, read)]);
				return __nsh_hv63;
			})() : null,
			() => hero ? gStrip(part((f) => gToolPills(f))) : gStrip(...actions, part((f) => gToolPills(f))),
			() => rows.ruler
		], __nsh_hv64);
		append(__nsh_hv58, __nsh_hv59);
		insert(__nsh_hv58, () => part((f) => gNavigation(f, wide, () => {
			if (f.columnsOpen) f.closeColumns?.();
			else f.now.run?.();
		})), __nsh_hv59);
		return __nsh_hv58;
	})();
}
function gAbout(f) {
	const { title } = gListing(f.rows.find((row) => row.focused));
	return (() => {
		const __nsh_hv65 = element("text");
		prop(__nsh_hv65, "style", {
			color: "#D7E1E9",
			maxWidth: 680,
			height: 42,
			lineHeight: 21,
			fontSize: 15,
			numberOfLines: 2,
			textOverflow: "ellipsis"
		});
		insert(__nsh_hv65, () => title && f.description || " ");
		return __nsh_hv65;
	})();
}
function gEmpty(f) {
	return [f.emptyMessage ? (() => {
		const __nsh_hv66 = element("text");
		prop(__nsh_hv66, "style", {
			color: gText,
			fontSize: 17,
			paddingVertical: 14
		});
		insert(__nsh_hv66, () => f.emptyMessage);
		return __nsh_hv66;
	})() : null, (() => {
		const __nsh_hv67 = element("view");
		prop(__nsh_hv67, "style", { flexDirection: "row" });
		insert(__nsh_hv67, () => gControl("cinema-guide-empty-action", f.emptyAction, "Action"));
		return __nsh_hv67;
	})()];
}
function renderGuide(f, spot) {
	const { preview } = f;
	const current = f.rows.find((row) => row.focused);
	const wide = windowSize().width - f.columnsWidth >= 720 && windowSize().height >= 480;
	let page = null;
	const home = () => {
		page?.scrollTo({
			y: 0,
			animated: false
		});
		if (f.compact) f.toggleLayout?.();
		else if (f.columnsOpen) f.closeColumns?.();
		else f.now.run?.();
	};
	const { hero, shelf, detail } = f.compact ? {
		hero: 0,
		shelf: 0,
		detail: false
	} : homeFrame(wide);
	const actions = f.compact || f.covered ? [] : [
		preview.playing && preview.open ? gPill("cinema-guide-preview", "Return to player", preview.open, { selected: preview.focused }) : null,
		current?.select ? gPill("cinema-home-play", current.live ? "Watch live" : "Open", unlessPanned(current.select), { selected: !preview.focused }) : null,
		gStep("cinema-home-guide", "TV Guide", f.toggleLayout),
		gStep("cinema-home-options", "Options", unlessPanned(current?.menu))
	];
	return (() => {
		const __nsh_hv68 = element("view");
		prop(__nsh_hv68, "testID", "cinema-guide");
		prop(__nsh_hv68, "style", {
			flex: 1,
			minHeight: 0,
			backgroundColor: gInk
		});
		const __nsh_hv69 = element("view");
		bindProp(__nsh_hv69, "style", () => ({
			flex: 1,
			minHeight: 0,
			marginLeft: f.columnsWidth,
			paddingHorizontal: wide ? 24 : 10,
			paddingTop: 10,
			gap: 8
		}));
		const __nsh_hv75 = element("scroll");
		prop(__nsh_hv75, "ref", (node) => {
			page = node;
		});
		bindProp(__nsh_hv75, "contentOffset", () => ({ y: f.compact ? 0 : untracked(() => spot?.at?.(f) ?? 0) * (gFilledRow(wide, false) + 8) }));
		prop(__nsh_hv75, "style", {
			flex: 1,
			minHeight: 0
		});
		prop(__nsh_hv75, "contentStyle", { paddingBottom: 8 });
		insert(__nsh_hv75, [() => gBands(f, wide), () => gEmpty(f)]);
		append(__nsh_hv69, __nsh_hv75);
		insert(__nsh_hv69, [
			() => hero && f.covered ? (() => {
				const __nsh_hv70 = element("view");
				prop(__nsh_hv70, "accessible", false);
				prop(__nsh_hv70, "style", {
					height: hero + (shelf ? shelf + 8 : 0),
					flexShrink: 0,
					overflow: "hidden",
					borderRadius: 18,
					pointerEvents: "none"
				});
				insert(__nsh_hv70, () => mBackdrop(4));
				return __nsh_hv70;
			})() : null,
			() => hero && !f.covered ? (() => {
				const __nsh_hv71 = element("view");
				prop(__nsh_hv71, "testID", "cinema-live-home");
				spread(__nsh_hv71, panWatch());
				prop(__nsh_hv71, "style", {
					height: hero,
					flexShrink: 0,
					overflow: "hidden",
					borderRadius: 18,
					paddingHorizontal: wide ? 32 : 14,
					gap: 8,
					justifyContent: "center"
				});
				const __nsh_hv72 = element("view");
				prop(__nsh_hv72, "style", { height: 46 });
				const __nsh_hv73 = element("scroll");
				prop(__nsh_hv73, "horizontal", true);
				prop(__nsh_hv73, "style", { height: 46 });
				prop(__nsh_hv73, "contentStyle", {
					flexDirection: "row",
					gap: 8,
					alignItems: "center"
				});
				insert(__nsh_hv73, actions);
				append(__nsh_hv72, __nsh_hv73);
				append(__nsh_hv71, __nsh_hv72);
				insert(__nsh_hv71, [
					() => mBackdrop(4),
					() => gHeadline(f, wide && detail ? 44 : 26),
					() => detail ? gAbout(f) : null
				], __nsh_hv72);
				return __nsh_hv71;
			})() : null,
			() => shelf && !f.covered ? (() => {
				const __nsh_hv74 = element("view");
				spread(__nsh_hv74, panWatch());
				prop(__nsh_hv74, "style", {
					height: shelf,
					flexShrink: 0,
					gap: 8,
					paddingTop: 6
				});
				insert(__nsh_hv74, [() => gLine(gJoin([f.groups.label, f.time]), 17, gText), () => gShelf(f, wide)]);
				return __nsh_hv74;
			})() : null,
			() => !hero && gFocusLine() ? gFocusText(f.covered ? "" : gFocus(f)) : null,
			() => hero ? gStrip(gToolPills(f)) : gStrip(...actions, gToolPills(f)),
			() => gRuler(() => f, wide)
		], __nsh_hv75);
		append(__nsh_hv68, __nsh_hv69);
		insert(__nsh_hv68, () => gNavigation(f, wide, home), __nsh_hv69);
		return __nsh_hv68;
	})();
}
const tones = [
	"#184959",
	"#4A365D",
	"#883E42",
	"#284574",
	"#255A50",
	"#87512B"
];
const mInk = "#090C13";
const mText = "#FFFFFF";
const mSoft = "#E6ECF5";
const mDim = "#BDCADC";
const mGlass = "#1D2638E6";
const mPicked = "#25534E";
const mCaption = "#151E2D";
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
		const __nsh_hv76 = element("view");
		prop(__nsh_hv76, "accessible", false);
		prop(__nsh_hv76, "style", {
			...mFill,
			overflow: "hidden",
			pointerEvents: "none"
		});
		const __nsh_hv77 = element("view");
		prop(__nsh_hv77, "accessible", false);
		prop(__nsh_hv77, "style", {
			...mFill,
			backgroundImage: `linear-gradient(to right, ${mInk} 0%, ${tint} 100%)`
		});
		append(__nsh_hv76, __nsh_hv77);
		insert(__nsh_hv76, () => shades.map((shade) => (() => {
			const __nsh_hv78 = element("view");
			prop(__nsh_hv78, "accessible", false);
			prop(__nsh_hv78, "style", {
				...mFill,
				backgroundImage: shade
			});
			return __nsh_hv78;
		})()));
		return __nsh_hv76;
	})();
}
function mBackdrop(index) {
	return mPhoto(index, [windowSize().width < 720 ? `linear-gradient(to right, ${mInk}F2 0%, ${mInk}B0 65%, ${mInk}70 100%)` : `linear-gradient(to right, ${mInk}E6 0%, ${mInk}A0 36%, ${mInk}1A 70%, ${mInk}00 100%)`, `linear-gradient(to bottom, ${mInk}73 0%, ${mInk}00 20%, ${mInk}33 42%, ${mInk}D9 68%, ${mInk} 88%)`]);
}
function mCardArt(index, value) {
	return (() => {
		const __nsh_hv79 = element("view");
		prop(__nsh_hv79, "style", {
			width: "100%",
			aspectRatio: 2.1,
			overflow: "hidden",
			backgroundColor: mBlank
		});
		insert(__nsh_hv79, [() => mPhoto(1 + (3 + index) % 6, [`linear-gradient(to bottom, ${mInk}00 60%, ${mInk}59 100%)`]), () => value ? (() => {
			const __nsh_hv80 = element("view");
			prop(__nsh_hv80, "style", {
				position: "absolute",
				right: 0,
				bottom: 0,
				left: 0,
				height: 4,
				backgroundColor: "#FFFFFF59"
			});
			const __nsh_hv81 = element("view");
			prop(__nsh_hv81, "style", {
				height: 4,
				width: `${value}%`,
				backgroundColor: "#68EFCB"
			});
			append(__nsh_hv80, __nsh_hv81);
			return __nsh_hv80;
		})() : null]);
		return __nsh_hv79;
	})();
}
function mCardText(title, value, focused) {
	return (() => {
		const __nsh_hv82 = element("view");
		prop(__nsh_hv82, "style", {
			paddingHorizontal: 14,
			paddingVertical: 10,
			gap: 2,
			minHeight: 62
		});
		const __nsh_hv83 = element("text");
		prop(__nsh_hv83, "style", {
			color: focused ? mInk : mText,
			fontSize: 17,
			fontWeight: "600",
			numberOfLines: 2,
			textOverflow: "ellipsis"
		});
		insert(__nsh_hv83, title);
		append(__nsh_hv82, __nsh_hv83);
		insert(__nsh_hv82, () => value ? (() => {
			const __nsh_hv84 = element("text");
			prop(__nsh_hv84, "style", {
				color: focused ? "#4A4648" : mDim,
				fontSize: 14,
				fontWeight: "500",
				numberOfLines: 1
			});
			insert(__nsh_hv84, () => mWatched(value));
			return __nsh_hv84;
		})() : null);
		return __nsh_hv82;
	})();
}
function mPill({ id, label, name, run, focused, selected, destructive, large, wide }) {
	if (!run && !label) return null;
	const reveal = mReveal(focused);
	return (() => {
		const __nsh_hv85 = element("view");
		prop(__nsh_hv85, "testID", id);
		prop(__nsh_hv85, "accessible", true);
		prop(__nsh_hv85, "role", "button");
		prop(__nsh_hv85, "accessibilityLabel", name ?? label);
		prop(__nsh_hv85, "accessibilityState", {
			disabled: !run,
			selected: !!selected
		});
		prop(__nsh_hv85, "hoverStyle", { opacity: .84 });
		prop(__nsh_hv85, "activeStyle", { opacity: .64 });
		prop(__nsh_hv85, "onPress", run);
		((__nsh_ho, __nsh_hk) => ref(__nsh_ho[__nsh_hk], __nsh_hv85) || (__nsh_ho[__nsh_hk] = __nsh_hv85))(reveal, "ref");
		bindProp(__nsh_hv85, "onLayout", () => reveal.onLayout);
		prop(__nsh_hv85, "style", {
			width: wide ? "100%" : void 0,
			minHeight: large ? 54 : 44,
			minWidth: large ? 54 : 44,
			maxWidth: "100%",
			flexShrink: 0,
			paddingHorizontal: large ? 24 : 16,
			borderWidth: 1,
			borderRadius: 27,
			borderColor: focused ? mText : mLine,
			backgroundColor: focused || large && !destructive ? "#68EFCB" : selected ? mPicked : mGlass,
			alignItems: "center",
			justifyContent: "center"
		});
		const __nsh_hv86 = element("text");
		prop(__nsh_hv86, "style", {
			color: focused || large && !destructive ? destructive ? "#9E1B12" : mInk : !run ? mDim : destructive ? mRed : mText,
			fontSize: large ? 19 : 16,
			fontWeight: focused || selected || large ? "600" : "500",
			numberOfLines: 1,
			textOverflow: "ellipsis"
		});
		insert(__nsh_hv86, destructive ? "! " + label : label);
		append(__nsh_hv85, __nsh_hv86);
		return __nsh_hv85;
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
		const __nsh_hv87 = element("view");
		prop(__nsh_hv87, "style", mRow);
		insert(__nsh_hv87, [() => mStep(id + "-previous", "‹ Previous", previous), () => mStep(id + "-next", "Next ›", next)]);
		return __nsh_hv87;
	})() : null;
}
function mTitle(text, size, lines = 1) {
	return (() => {
		const __nsh_hv88 = element("text");
		prop(__nsh_hv88, "accessible", true);
		prop(__nsh_hv88, "role", "header");
		prop(__nsh_hv88, "style", {
			color: mText,
			fontSize: size,
			fontWeight: size > 40 ? "800" : "600",
			numberOfLines: lines,
			textOverflow: "ellipsis"
		});
		insert(__nsh_hv88, text);
		return __nsh_hv88;
	})();
}
function mShelf(text) {
	return (() => {
		const __nsh_hv89 = element("text");
		prop(__nsh_hv89, "accessible", true);
		prop(__nsh_hv89, "role", "header");
		prop(__nsh_hv89, "style", {
			color: mDim,
			fontSize: 21,
			fontWeight: "600",
			numberOfLines: 1
		});
		insert(__nsh_hv89, text);
		return __nsh_hv89;
	})();
}
function mNote(text) {
	return text ? (() => {
		const __nsh_hv90 = element("text");
		prop(__nsh_hv90, "style", {
			color: mSoft,
			fontSize: 17,
			fontWeight: "500"
		});
		insert(__nsh_hv90, text);
		return __nsh_hv90;
	})() : null;
}
function mBody(text) {
	return text ? (() => {
		const __nsh_hv91 = element("text");
		prop(__nsh_hv91, "style", {
			color: mText,
			fontSize: 17
		});
		insert(__nsh_hv91, text);
		return __nsh_hv91;
	})() : null;
}
function mTop(id, label, close) {
	const text = close.label || (close.run ? "‹ Back" : "");
	return [() => mPill({
		...close,
		id: id + "-close",
		label: text,
		name: text === "‹" ? "Back" : text
	}), (() => {
		const __nsh_hv92 = element("view");
		prop(__nsh_hv92, "style", { marginHorizontal: 8 });
		insert(__nsh_hv92, () => mTitle(label, 24));
		return __nsh_hv92;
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
		const __nsh_hv93 = element("view");
		prop(__nsh_hv93, "style", { gap: 5 });
		const __nsh_hv94 = element("text");
		prop(__nsh_hv94, "style", {
			color: mSoft,
			fontSize: 13,
			fontWeight: "600",
			numberOfLines: 1
		});
		insert(__nsh_hv94, () => mWatched(value));
		const __nsh_hv95 = element("view");
		prop(__nsh_hv95, "style", {
			height: 3,
			borderRadius: 2,
			overflow: "hidden",
			backgroundColor: "#FFFFFF4D"
		});
		const __nsh_hv96 = element("view");
		prop(__nsh_hv96, "style", {
			height: 3,
			width: `${value}%`,
			backgroundColor: "#68EFCB"
		});
		append(__nsh_hv95, __nsh_hv96);
		append(__nsh_hv93, __nsh_hv94);
		append(__nsh_hv93, __nsh_hv95);
		return __nsh_hv93;
	})() : null;
}
function mountedMedia(read) {
	const faces = computed((previous) => {
		const f = read();
		if (f.page === "detail") return [];
		return f.cards.map((card, index) => {
			const last = previous?.[index];
			const { title, focused } = card;
			const art = f.offset + index;
			const value = mPercent(card.completed, card.positionSecs, card.durationSecs);
			const sameProgress = last && last.value === value;
			return {
				art,
				value,
				title,
				focused,
				picture: sameProgress && last.art === art ? last.picture : mCardArt(art, value),
				caption: sameProgress && last.title === title && last.focused === focused ? last.caption : mCardText(title, value, focused)
			};
		});
	});
	return [() => {
		const f = read();
		return f.page === "detail" ? mDetail(f) : mBrowse(f, faces());
	}];
}
const mountedViews = {
	movies: mountedMedia,
	shows: mountedMedia
};
function mCard(id, card, index, art, face) {
	const value = face?.value ?? mPercent(card.completed, card.positionSecs, card.durationSecs);
	const reveal = mReveal(card.focused);
	return (() => {
		const __nsh_hv97 = element("view");
		prop(__nsh_hv97, "testID", id + "-" + index);
		prop(__nsh_hv97, "accessible", true);
		bindProp(__nsh_hv97, "role", () => card.select ? "button" : void 0);
		bindProp(__nsh_hv97, "accessibilityLabel", () => [card.title, mWatched(value)].filter(Boolean).join(", "));
		prop(__nsh_hv97, "hoverStyle", { opacity: .84 });
		prop(__nsh_hv97, "activeStyle", { opacity: .64 });
		bindProp(__nsh_hv97, "onPress", () => card.select);
		((__nsh_ho, __nsh_hk) => ref(__nsh_ho[__nsh_hk], __nsh_hv97) || (__nsh_ho[__nsh_hk] = __nsh_hv97))(reveal, "ref");
		bindProp(__nsh_hv97, "onLayout", () => reveal.onLayout);
		bindProp(__nsh_hv97, "style", () => ({
			flex: 1,
			minWidth: 0,
			borderWidth: 3,
			borderRadius: 18,
			borderColor: card.focused ? "#68EFCB" : "#00000000",
			backgroundColor: card.focused ? "#68EFCB" : mCaption,
			overflow: "hidden"
		}));
		insert(__nsh_hv97, [() => face?.picture ?? mCardArt(art, value), () => face?.caption ?? mCardText(card.title, value, card.focused)]);
		return __nsh_hv97;
	})();
}
function mBrowse(f, faces) {
	const id = "cinema-" + f.kind;
	const picked = f.cards.find((item) => item.focused);
	const progress = picked ? mPercent(picked.completed, picked.positionSecs, picked.durationSecs) : 0;
	const small = windowSize().width < 1040 || windowSize().height < 550;
	const poster = picked ? 1 + (3 + f.offset + f.cards.indexOf(picked)) % 6 : 0;
	const columns = f.columns > 0 && Number.isFinite(f.columns) ? Math.max(1, Math.floor(f.columns)) : 1;
	const count = [f.cards.length ? `${f.offset + 1}–${f.offset + f.cards.length}` : "", f.hasMore ? "More available" : ""].filter(Boolean).join(" · ");
	const empty = f.empty || !f.cards.length;
	return (() => {
		const __nsh_hv98 = element("view");
		prop(__nsh_hv98, "testID", id);
		bindProp(__nsh_hv98, "style", () => ({
			width: windowSize().width,
			height: windowSize().height,
			minHeight: 0,
			backgroundColor: mInk
		}));
		const __nsh_hv99 = element("view");
		prop(__nsh_hv99, "style", {
			flexDirection: "row",
			alignItems: "center",
			paddingHorizontal: small ? 12 : 24,
			paddingTop: 10,
			paddingBottom: 8,
			gap: 10
		});
		insert(__nsh_hv99, [
			() => mTop(id, f.kind === "movies" ? "Movies" : "Shows", f.close),
			() => !small ? (() => {
				const __nsh_hv100 = element("view");
				prop(__nsh_hv100, "style", { flex: 1 });
				return __nsh_hv100;
			})() : null,
			() => !small ? f.tabs.map((tab, index) => mAction(id + "-tab-" + index, tab)) : null,
			() => !small ? f.tools.map((tool, index) => mAction(id + "-tool-" + index, tool)) : null
		]);
		const __nsh_hv104 = element("scroll");
		prop(__nsh_hv104, "style", {
			flex: 1,
			minHeight: 0
		});
		prop(__nsh_hv104, "contentStyle", {
			paddingHorizontal: small ? 14 : 32,
			paddingTop: 6,
			paddingBottom: 24,
			gap: small ? 8 : 14
		});
		const __nsh_hv105 = element("view");
		prop(__nsh_hv105, "style", {
			...mRow,
			gap: small ? 4 : 8
		});
		insert(__nsh_hv105, [
			() => mAction(id + "-source", f.source, "Source"),
			() => mStep(id + "-category-previous", small ? "‹" : "‹ Category", f.previousCategory),
			() => mAction(id + "-category", f.category, "Categories"),
			() => mStep(id + "-category-next", small ? "›" : "Category ›", f.nextCategory)
		]);
		const __nsh_hv110 = element("view");
		prop(__nsh_hv110, "style", mRow);
		insert(__nsh_hv110, [
			() => mAction(id + "-empty-action", f.emptyAction),
			() => f.retry?.run ? mAction(id + "-retry", f.retry, "Retry") : null,
			() => f.loadMore?.run ? mAction(id + "-load-more", f.loadMore, "Load more") : null
		]);
		append(__nsh_hv104, __nsh_hv105);
		append(__nsh_hv104, __nsh_hv110);
		insert(__nsh_hv104, [
			() => f.searchVisible ? mNote("Search is open") : null,
			() => f.heroTitle && windowSize().height < 450 ? mTitle(f.heroTitle, 22, 1) : null,
			() => progress > 0 && progress < 100 ? mProgress(progress) : null,
			() => f.status ? mBody(f.status) : null
		], __nsh_hv105);
		insert(__nsh_hv104, [
			() => count || f.previousPage || f.nextPage ? (() => {
				const __nsh_hv106 = element("view");
				prop(__nsh_hv106, "style", {
					...mRow,
					justifyContent: "space-between",
					paddingTop: 8
				});
				insert(__nsh_hv106, [() => count ? mShelf((f.category?.label || "Library") + "   ·   " + count) : (() => {
					return element("view");
				})(), () => mPager(id, f.previousPage, f.nextPage)]);
				return __nsh_hv106;
			})() : null,
			() => Array.from({ length: Math.ceil(f.cards.length / columns) }, (_, row) => (() => {
				const __nsh_hv108 = element("view");
				prop(__nsh_hv108, "style", {
					flexDirection: "row",
					alignItems: "flex-start",
					gap: small ? 10 : 20
				});
				insert(__nsh_hv108, () => Array.from({ length: columns }, (_, column) => {
					const index = row * columns + column;
					const card = f.cards[index];
					return card ? mCard(id, card, index, f.offset + index, faces?.[index]) : (() => {
						const __nsh_hv109 = element("view");
						prop(__nsh_hv109, "style", {
							flex: 1,
							minWidth: 0
						});
						return __nsh_hv109;
					})();
				}));
				return __nsh_hv108;
			})()),
			() => empty ? mBody(f.emptyText || (f.loading ? "Loading titles…" : "No titles in this view")) : null
		], __nsh_hv110);
		append(__nsh_hv98, __nsh_hv99);
		append(__nsh_hv98, __nsh_hv104);
		insert(__nsh_hv98, () => mBackdrop(poster), __nsh_hv99);
		insert(__nsh_hv98, [() => small ? (() => {
			const __nsh_hv101 = element("scroll");
			prop(__nsh_hv101, "horizontal", true);
			prop(__nsh_hv101, "style", {
				height: 50,
				flexShrink: 0
			});
			prop(__nsh_hv101, "contentStyle", {
				paddingHorizontal: 12,
				flexDirection: "row",
				gap: 7
			});
			insert(__nsh_hv101, [() => f.tools.map((tool, index) => mAction(id + "-tool-" + index, tool)), () => f.tabs.map((tab, index) => mAction(id + "-tab-" + index, tab))]);
			return __nsh_hv101;
		})() : null, () => f.heroTitle && windowSize().height >= 450 ? (() => {
			const __nsh_hv102 = element("view");
			bindProp(__nsh_hv102, "style", () => ({
				flexDirection: "row",
				alignItems: "center",
				flexShrink: 0,
				paddingHorizontal: small ? 14 : 32,
				paddingVertical: windowSize().height < 650 ? 6 : 18,
				gap: 10
			}));
			const __nsh_hv103 = element("view");
			prop(__nsh_hv103, "style", {
				flex: 1,
				minWidth: 0,
				gap: 4
			});
			insert(__nsh_hv103, [
				() => windowSize().height >= 780 ? gLine(f.kind === "movies" ? "CINEMA   /   MOVIES" : "CINEMA   /   SERIES", 14, "#68EFCB") : null,
				() => mTitle(f.heroTitle, small ? 24 : windowSize().height < 780 ? 34 : 46, 1),
				() => f.heroMetadata ? gLine(f.heroMetadata, small ? 13 : 16, mSoft) : null
			]);
			append(__nsh_hv102, __nsh_hv103);
			insert(__nsh_hv102, () => picked?.select ? mPill({
				id: id + "-feature",
				label: "View details",
				run: picked.select,
				focused: true
			}) : null);
			return __nsh_hv102;
		})() : null], __nsh_hv104);
		return __nsh_hv98;
	})();
}
function mEpisode(id, episode, index) {
	const reveal = mReveal(episode.focused);
	const value = mPercent(episode.completed, episode.positionSecs, episode.durationSecs);
	return (() => {
		const __nsh_hv111 = element("view");
		((__nsh_ho, __nsh_hk) => ref(__nsh_ho[__nsh_hk], __nsh_hv111) || (__nsh_ho[__nsh_hk] = __nsh_hv111))(reveal, "ref");
		bindProp(__nsh_hv111, "onLayout", () => reveal.onLayout);
		bindProp(__nsh_hv111, "style", () => ({
			width: 272,
			borderWidth: 3,
			borderRadius: 18,
			borderColor: episode.focused ? mText : episode.selected ? "#FFFFFF80" : "#00000000",
			backgroundColor: episode.focused ? mText : mCaption,
			overflow: "hidden"
		}));
		const __nsh_hv112 = element("view");
		prop(__nsh_hv112, "testID", id);
		prop(__nsh_hv112, "accessible", true);
		bindProp(__nsh_hv112, "role", () => episode.select || episode.run ? "button" : void 0);
		bindProp(__nsh_hv112, "accessibilityLabel", () => episode.label);
		bindProp(__nsh_hv112, "accessibilityState", () => ({ selected: episode.selected }));
		prop(__nsh_hv112, "hoverStyle", { opacity: .84 });
		prop(__nsh_hv112, "activeStyle", { opacity: .64 });
		bindProp(__nsh_hv112, "onPress", () => episode.select ?? episode.run);
		insert(__nsh_hv112, [() => mCardArt(index, value), () => mCardText(episode.label, value, episode.focused)]);
		append(__nsh_hv111, __nsh_hv112);
		insert(__nsh_hv111, () => episode.select && episode.run ? (() => {
			const __nsh_hv113 = element("view");
			prop(__nsh_hv113, "style", {
				paddingHorizontal: 12,
				paddingBottom: 12,
				alignItems: "flex-start"
			});
			insert(__nsh_hv113, () => mPill({
				id: id + "-play",
				label: "Play",
				name: "Play " + episode.label,
				run: episode.run
			}));
			return __nsh_hv113;
		})() : null);
		return __nsh_hv111;
	})();
}
function mDetail(f) {
	const small = windowSize().width < 720;
	const id = "cinema-" + f.kind;
	const strip = {
		flexDirection: "row",
		alignItems: "flex-start",
		gap: 20,
		paddingVertical: 3
	};
	return (() => {
		const __nsh_hv114 = element("view");
		prop(__nsh_hv114, "testID", id + "-detail");
		prop(__nsh_hv114, "style", {
			flex: 1,
			minHeight: 0,
			backgroundColor: mInk
		});
		const __nsh_hv115 = element("scroll");
		prop(__nsh_hv115, "style", {
			flex: 1,
			minHeight: 0
		});
		prop(__nsh_hv115, "contentStyle", {
			paddingHorizontal: small ? 14 : 32,
			paddingTop: 20,
			paddingBottom: 32,
			gap: 20
		});
		const __nsh_hv116 = element("view");
		prop(__nsh_hv116, "style", mRow);
		insert(__nsh_hv116, () => mTop(id, f.kind === "movies" ? "Movies" : "Shows", f.close));
		const __nsh_hv117 = element("view");
		bindProp(__nsh_hv117, "style", () => ({
			width: "100%",
			maxWidth: 560,
			paddingTop: f.kind === "movies" ? 150 : 60,
			gap: 12
		}));
		insert(__nsh_hv117, [
			() => mTitle(f.title, windowSize().width < 720 ? 34 : 56, 3),
			() => mNote(f.metadata),
			() => mBody(f.plot),
			() => mBody(f.status),
			() => mProgress(mPercent(f.completed, f.positionSecs, f.durationSecs))
		]);
		append(__nsh_hv115, __nsh_hv116);
		append(__nsh_hv115, __nsh_hv117);
		insert(__nsh_hv115, [
			() => f.actions.length ? (() => {
				const __nsh_hv118 = element("view");
				prop(__nsh_hv118, "style", {
					...mRow,
					gap: 12,
					width: "100%",
					maxWidth: 520
				});
				insert(__nsh_hv118, () => f.actions.map((control, index) => mAction(id + "-action-" + index, control, void 0, true, index === 0)));
				return __nsh_hv118;
			})() : null,
			() => f.seasons.length || f.previousSeason || f.nextSeason ? (() => {
				const __nsh_hv119 = element("view");
				prop(__nsh_hv119, "style", {
					gap: 12,
					borderTopWidth: 1,
					borderColor: mLine,
					paddingTop: 18
				});
				const __nsh_hv120 = element("scroll");
				prop(__nsh_hv120, "horizontal", true);
				prop(__nsh_hv120, "contentStyle", strip);
				insert(__nsh_hv120, () => f.seasons.map((season, index) => mAction(id + "-season-" + index, season)));
				append(__nsh_hv119, __nsh_hv120);
				insert(__nsh_hv119, [() => mShelf("Seasons"), () => mPager(id + "-season", f.previousSeason, f.nextSeason)], __nsh_hv120);
				return __nsh_hv119;
			})() : null,
			() => f.episodes.length || f.previousPage || f.nextPage ? (() => {
				const __nsh_hv121 = element("view");
				prop(__nsh_hv121, "style", { gap: 8 });
				insert(__nsh_hv121, [
					() => f.kind === "shows" ? mShelf("Episodes") : null,
					() => mPager(id, f.previousPage, f.nextPage),
					() => f.episodes.length ? (() => {
						const __nsh_hv122 = element("scroll");
						prop(__nsh_hv122, "horizontal", true);
						prop(__nsh_hv122, "contentStyle", strip);
						insert(__nsh_hv122, () => f.episodes.map((episode, index) => mEpisode(id + "-episode-" + index, episode, index)));
						return __nsh_hv122;
					})() : null
				]);
				return __nsh_hv121;
			})() : null
		]);
		append(__nsh_hv114, __nsh_hv115);
		insert(__nsh_hv114, () => mBackdrop(f.kind === "movies" ? 4 : 5), __nsh_hv115);
		return __nsh_hv114;
	})();
}
function renderMedia(f) {
	return f.page === "detail" ? mDetail(f) : mBrowse(f);
}
const rColors = {
	bg: "#090C13",
	surface: "#131B29",
	card: "#1B2536",
	cardFocused: "#68EFCB",
	cardFocusedText: "#090C13",
	cardFocusedSub: "#3A3A3C",
	border: "#283447",
	borderSubtle: "#1F1F22",
	pillResting: "#283447",
	pillActive: "#68EFCB",
	pillActiveInk: "#090C13",
	danger: "#D9303E",
	dangerFocused: "#FF453A",
	text: "#FFFFFF",
	secondary: "#B9C4D7",
	muted: "#71717A",
	errorBg: "#2C1215",
	errorBorder: "#8F242F",
	errorText: "#FF9AA2",
	noticeBg: "#131B29",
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
	const active = Boolean(focused || selected);
	const bg = destructive ? focused ? rColors.dangerFocused : rColors.danger : active ? rColors.pillActive : onLight ? "#E5E5EA" : rColors.pillResting;
	const ink = destructive ? "#FFFFFF" : active ? rColors.pillActiveInk : onLight ? run ? "#090C13" : "#71717A" : run ? rColors.text : rColors.muted;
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
		prop(__nsh_hv123, "hoverStyle", { opacity: .84 });
		prop(__nsh_hv123, "activeStyle", { opacity: .64 });
		prop(__nsh_hv123, "onPress", run);
		((__nsh_ho, __nsh_hk) => ref(__nsh_ho[__nsh_hk], __nsh_hv123) || (__nsh_ho[__nsh_hk] = __nsh_hv123))(reveal, "ref");
		bindProp(__nsh_hv123, "onLayout", () => reveal.onLayout);
		prop(__nsh_hv123, "style", {
			minHeight: compact ? 38 : 46,
			flexShrink: 0,
			paddingHorizontal: compact ? 15 : 22,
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
			fontWeight: active || destructive ? "700" : "600",
			numberOfLines: 1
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
	const id = "cinema-recordings";
	const { width, height } = windowSize();
	const narrow = width < 710;
	const range = f.items.length ? `${f.offset + 1}–${f.offset + f.items.length}` : "";
	const countSummary = [range && f.total > 0 ? `${range} of ${f.total}` : range, f.active ? `${f.active} recording` : ""].filter(Boolean).join(" · ");
	return (() => {
		const __nsh_hv125 = element("view");
		bindProp(__nsh_hv125, "testID", () => "cinema-" + f.kind);
		bindProp(__nsh_hv125, "style", () => ({
			height,
			flexShrink: 0,
			backgroundColor: rColors.bg
		}));
		const __nsh_hv126 = element("view");
		bindProp(__nsh_hv126, "style", () => ({
			flexDirection: "row",
			alignItems: "center",
			paddingHorizontal: narrow ? 12 : 28,
			paddingTop: narrow ? 10 : 22,
			flexWrap: "wrap",
			paddingBottom: narrow ? 8 : 16,
			gap: narrow ? 8 : 16,
			borderBottomWidth: 1,
			borderColor: rColors.borderSubtle,
			backgroundColor: rColors.bg
		}));
		const __nsh_hv127 = element("view");
		prop(__nsh_hv127, "style", {
			flex: 1,
			minWidth: 0,
			gap: 3
		});
		const __nsh_hv128 = element("text");
		prop(__nsh_hv128, "accessible", true);
		prop(__nsh_hv128, "role", "header");
		bindProp(__nsh_hv128, "style", () => ({
			color: rColors.text,
			fontSize: narrow ? 23 : 34,
			fontWeight: "800",
			numberOfLines: 1
		}));
		insert(__nsh_hv128, () => f.title || "Recordings");
		append(__nsh_hv127, __nsh_hv128);
		insert(__nsh_hv127, () => countSummary ? (() => {
			const __nsh_hv129 = element("text");
			bindProp(__nsh_hv129, "style", () => ({
				color: rColors.secondary,
				fontSize: 15,
				fontWeight: "500",
				numberOfLines: 1
			}));
			insert(__nsh_hv129, countSummary);
			return __nsh_hv129;
		})() : null);
		const __nsh_hv130 = element("view");
		prop(__nsh_hv130, "style", {
			flexDirection: "row",
			flexWrap: "wrap",
			width: narrow ? "100%" : void 0,
			alignItems: "center",
			gap: 8
		});
		insert(__nsh_hv130, [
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
		append(__nsh_hv126, __nsh_hv127);
		append(__nsh_hv126, __nsh_hv130);
		insert(__nsh_hv126, () => rControl(id + "-close", f.close, "‹ Back"), __nsh_hv127);
		const __nsh_hv131 = element("scroll");
		prop(__nsh_hv131, "style", {
			flex: 1,
			minHeight: 0
		});
		prop(__nsh_hv131, "contentStyle", {
			paddingHorizontal: narrow ? 12 : 28,
			paddingVertical: 20,
			gap: 16
		});
		const __nsh_hv148 = element("view");
		prop(__nsh_hv148, "style", { gap: 10 });
		insert(__nsh_hv148, () => f.items.map((item, index) => {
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
			return (() => {
				const __nsh_hv149 = element("view");
				((__nsh_ho, __nsh_hk) => ref(__nsh_ho[__nsh_hk], __nsh_hv149) || (__nsh_ho[__nsh_hk] = __nsh_hv149))(reveal, "ref");
				bindProp(__nsh_hv149, "onLayout", () => reveal.onLayout);
				bindProp(__nsh_hv149, "style", () => ({
					flexDirection: "row",
					alignItems: "center",
					gap: narrow ? 6 : 14,
					paddingHorizontal: narrow ? 8 : 14,
					paddingVertical: 12,
					borderRadius: 16,
					borderWidth: 2,
					borderColor: item.focused ? rColors.cardFocused : rColors.borderSubtle,
					backgroundColor: item.focused ? rColors.cardFocused : rColors.card
				}));
				const __nsh_hv150 = element("view");
				prop(__nsh_hv150, "testID", itemId);
				prop(__nsh_hv150, "accessible", true);
				bindProp(__nsh_hv150, "role", () => item.select ? "button" : void 0);
				bindProp(__nsh_hv150, "accessibilityLabel", () => context ? item.title + ", " + context : item.title);
				prop(__nsh_hv150, "hoverStyle", { opacity: .84 });
				prop(__nsh_hv150, "activeStyle", { opacity: .64 });
				bindProp(__nsh_hv150, "onPress", () => item.select);
				prop(__nsh_hv150, "style", {
					flex: 1,
					minWidth: 0,
					minHeight: 56,
					flexDirection: "row",
					alignItems: "center",
					gap: 16
				});
				const __nsh_hv153 = element("view");
				prop(__nsh_hv153, "style", {
					flex: 1,
					minWidth: 0,
					gap: 4
				});
				const __nsh_hv154 = element("view");
				prop(__nsh_hv154, "style", {
					flexDirection: narrow ? "column" : "row",
					alignItems: narrow ? "flex-start" : "center",
					gap: narrow ? 4 : 10
				});
				const __nsh_hv155 = element("text");
				bindProp(__nsh_hv155, "style", () => ({
					flex: narrow ? void 0 : 1,
					minWidth: 0,
					color: item.focused ? rColors.cardFocusedText : rColors.text,
					fontSize: narrow ? 17 : 19,
					fontWeight: "700",
					numberOfLines: 1
				}));
				insert(__nsh_hv155, () => item.title);
				append(__nsh_hv154, __nsh_hv155);
				insert(__nsh_hv154, () => item.statusLabel ? (() => {
					const __nsh_hv156 = element("view");
					bindProp(__nsh_hv156, "style", () => ({
						flexDirection: "row",
						alignItems: "center",
						gap: 6,
						paddingHorizontal: 11,
						paddingVertical: 4,
						borderRadius: 999,
						backgroundColor: tone.bg,
						flexShrink: 0
					}));
					const __nsh_hv158 = element("text");
					bindProp(__nsh_hv158, "style", () => ({
						color: tone.ink,
						fontSize: 12,
						fontWeight: "700",
						numberOfLines: 1
					}));
					insert(__nsh_hv158, () => item.statusLabel);
					append(__nsh_hv156, __nsh_hv158);
					insert(__nsh_hv156, () => tone.dot ? (() => {
						const __nsh_hv157 = element("view");
						bindProp(__nsh_hv157, "style", () => ({
							width: 7,
							height: 7,
							borderRadius: 999,
							backgroundColor: tone.dot
						}));
						return __nsh_hv157;
					})() : null, __nsh_hv158);
					return __nsh_hv156;
				})() : null);
				append(__nsh_hv153, __nsh_hv154);
				insert(__nsh_hv153, [() => subtitle ? (() => {
					const __nsh_hv159 = element("text");
					bindProp(__nsh_hv159, "style", () => ({
						color: item.focused ? rColors.cardFocusedSub : rColors.secondary,
						fontSize: 14,
						fontWeight: "500",
						numberOfLines: narrow ? 2 : 1
					}));
					insert(__nsh_hv159, subtitle);
					return __nsh_hv159;
				})() : null, () => item.reason ? (() => {
					const __nsh_hv160 = element("text");
					bindProp(__nsh_hv160, "style", () => ({
						color: item.focused ? rColors.cardFocusedSub : rColors.muted,
						fontSize: 13,
						numberOfLines: 1
					}));
					insert(__nsh_hv160, () => item.reason);
					return __nsh_hv160;
				})() : null]);
				append(__nsh_hv150, __nsh_hv153);
				insert(__nsh_hv150, () => narrow ? null : (() => {
					const __nsh_hv151 = element("view");
					prop(__nsh_hv151, "style", {
						width: 64,
						height: 46,
						borderRadius: 11,
						backgroundColor: tileBg,
						justifyContent: "center",
						alignItems: "center",
						flexShrink: 0
					});
					const __nsh_hv152 = element("text");
					prop(__nsh_hv152, "style", {
						color: "#FFFFFF",
						fontSize: 16,
						fontWeight: "800",
						numberOfLines: 1
					});
					insert(__nsh_hv152, initials);
					append(__nsh_hv151, __nsh_hv152);
					return __nsh_hv151;
				})(), __nsh_hv153);
				append(__nsh_hv149, __nsh_hv150);
				insert(__nsh_hv149, () => item.options ? rPill({
					id: itemId + "-options",
					label: "Options",
					accessibleName: "Options for " + item.title,
					run: item.options,
					compact: true,
					onLight: item.focused
				}) : null);
				return __nsh_hv149;
			})();
		}));
		append(__nsh_hv131, __nsh_hv148);
		insert(__nsh_hv131, [
			() => f.error ? (() => {
				const __nsh_hv132 = element("view");
				bindProp(__nsh_hv132, "style", () => ({
					backgroundColor: rColors.errorBg,
					borderWidth: 1,
					borderColor: rColors.errorBorder,
					borderRadius: 16,
					paddingHorizontal: 18,
					paddingVertical: 14
				}));
				const __nsh_hv133 = element("text");
				bindProp(__nsh_hv133, "style", () => ({
					color: rColors.errorText,
					fontSize: 15,
					fontWeight: "600"
				}));
				insert(__nsh_hv133, () => f.error);
				append(__nsh_hv132, __nsh_hv133);
				return __nsh_hv132;
			})() : null,
			() => f.status || f.requirements ? (() => {
				const __nsh_hv134 = element("view");
				bindProp(__nsh_hv134, "style", () => ({
					backgroundColor: rColors.surface,
					borderWidth: 1,
					borderColor: rColors.borderSubtle,
					borderRadius: 16,
					paddingHorizontal: 18,
					paddingVertical: 14,
					gap: 4
				}));
				insert(__nsh_hv134, [() => f.status ? (() => {
					const __nsh_hv135 = element("text");
					bindProp(__nsh_hv135, "style", () => ({
						color: rColors.text,
						fontSize: 15,
						fontWeight: "600"
					}));
					insert(__nsh_hv135, () => f.status);
					return __nsh_hv135;
				})() : null, () => f.requirements ? (() => {
					const __nsh_hv136 = element("text");
					bindProp(__nsh_hv136, "style", () => ({
						color: rColors.secondary,
						fontSize: 14
					}));
					insert(__nsh_hv136, () => f.requirements);
					return __nsh_hv136;
				})() : null]);
				return __nsh_hv134;
			})() : null,
			() => f.notice ? (() => {
				const __nsh_hv137 = element("view");
				bindProp(__nsh_hv137, "style", () => ({
					flexDirection: "row",
					gap: 14,
					backgroundColor: rColors.noticeBg,
					borderWidth: 1,
					borderColor: rColors.border,
					borderRadius: 18,
					padding: 18
				}));
				const __nsh_hv138 = element("view");
				bindProp(__nsh_hv138, "style", () => ({
					width: 4,
					borderRadius: 999,
					backgroundColor: rColors.noticeAccent
				}));
				const __nsh_hv139 = element("view");
				prop(__nsh_hv139, "style", {
					flex: 1,
					minWidth: 0,
					gap: 6
				});
				const __nsh_hv140 = element("text");
				prop(__nsh_hv140, "accessible", true);
				prop(__nsh_hv140, "role", "header");
				bindProp(__nsh_hv140, "style", () => ({
					color: rColors.text,
					fontSize: 20,
					fontWeight: "700"
				}));
				insert(__nsh_hv140, () => f.notice.title);
				append(__nsh_hv139, __nsh_hv140);
				insert(__nsh_hv139, [() => f.notice.description ? (() => {
					const __nsh_hv141 = element("text");
					bindProp(__nsh_hv141, "style", () => ({
						color: rColors.secondary,
						fontSize: 15
					}));
					insert(__nsh_hv141, () => f.notice.description);
					return __nsh_hv141;
				})() : null, () => f.notice.lines.map((line) => line ? (() => {
					const __nsh_hv142 = element("text");
					bindProp(__nsh_hv142, "style", () => ({
						color: rColors.text,
						fontSize: 14
					}));
					insert(__nsh_hv142, line);
					return __nsh_hv142;
				})() : null)]);
				append(__nsh_hv137, __nsh_hv138);
				append(__nsh_hv137, __nsh_hv139);
				return __nsh_hv137;
			})() : null,
			() => f.actions.length ? (() => {
				const __nsh_hv143 = element("view");
				bindProp(__nsh_hv143, "style", () => ({
					backgroundColor: rColors.card,
					borderWidth: 1,
					borderColor: rColors.border,
					borderRadius: 20,
					padding: 20,
					gap: 14
				}));
				insert(__nsh_hv143, [() => f.focusedTitle || f.focusedStatus ? (() => {
					const __nsh_hv144 = element("view");
					prop(__nsh_hv144, "style", { gap: 4 });
					insert(__nsh_hv144, [() => f.focusedTitle ? (() => {
						const __nsh_hv145 = element("text");
						prop(__nsh_hv145, "accessible", true);
						prop(__nsh_hv145, "role", "header");
						bindProp(__nsh_hv145, "style", () => ({
							color: rColors.text,
							fontSize: 24,
							fontWeight: "800",
							numberOfLines: 1
						}));
						insert(__nsh_hv145, () => f.focusedTitle);
						return __nsh_hv145;
					})() : null, () => f.focusedStatus ? (() => {
						const __nsh_hv146 = element("text");
						bindProp(__nsh_hv146, "style", () => ({
							color: rColors.secondary,
							fontSize: 15
						}));
						insert(__nsh_hv146, () => f.focusedStatus);
						return __nsh_hv146;
					})() : null]);
					return __nsh_hv144;
				})() : null, () => f.actions.length ? (() => {
					const __nsh_hv147 = element("view");
					prop(__nsh_hv147, "style", {
						flexDirection: "row",
						flexWrap: "wrap",
						gap: 10
					});
					insert(__nsh_hv147, () => f.actions.map((action, index) => rControl(id + "-action-" + index, action)));
					return __nsh_hv147;
				})() : null]);
				return __nsh_hv143;
			})() : null
		], __nsh_hv148);
		insert(__nsh_hv131, () => !f.items.length ? (() => {
			const __nsh_hv161 = element("view");
			bindProp(__nsh_hv161, "style", () => ({
				backgroundColor: rColors.surface,
				borderWidth: 1,
				borderColor: rColors.borderSubtle,
				borderRadius: 20,
				padding: 36,
				alignItems: "center",
				justifyContent: "center"
			}));
			const __nsh_hv162 = element("text");
			bindProp(__nsh_hv162, "style", () => ({
				color: rColors.secondary,
				fontSize: 17,
				fontWeight: "500"
			}));
			insert(__nsh_hv162, () => f.emptyMessage || "No recordings in this view");
			append(__nsh_hv161, __nsh_hv162);
			return __nsh_hv161;
		})() : null);
		append(__nsh_hv125, __nsh_hv126);
		append(__nsh_hv125, __nsh_hv131);
		return __nsh_hv125;
	})();
}
const views = {
	guide: guideView,
	movies: renderMedia,
	shows: renderMedia,
	recordings: renderRecordings
};
function renderSports(s) {
	const pick = s.games.find((g) => g.active) ?? s.games[0];
	const compact = s.width < 640 || s.height < 500;
	const cols = Math.max(1, s.columns);
	const rows = Array.from(new Set(s.games.map((g) => g.slotRow))).sort((a, b) => a - b);
	const mint = "#68EFCB";
	function teams(g, hero = false) {
		const size = hero ? compact ? 38 : 72 : compact ? 26 : 42;
		const pair = g.sides?.length === 2 && g.sides.some((side) => !!side.badge);
		const ink = hero || !g.active ? "#FFFFFF" : mInk;
		return pair ? (() => {
			const __nsh_hv163 = element("view");
			prop(__nsh_hv163, "style", {
				flexDirection: "row",
				alignItems: "center",
				gap: compact ? 6 : 12
			});
			insert(__nsh_hv163, () => g.sides?.map((side) => (() => {
				const __nsh_hv164 = element("view");
				prop(__nsh_hv164, "style", {
					flex: 1,
					minWidth: 0,
					alignItems: "center",
					gap: 4
				});
				const __nsh_hv165 = element("view");
				prop(__nsh_hv165, "style", {
					height: size,
					justifyContent: "center"
				});
				insert(__nsh_hv165, () => side.badge ? (() => {
					const __nsh_hv166 = element("image");
					prop(__nsh_hv166, "accessible", false);
					bindProp(__nsh_hv166, "src", () => side.badge);
					prop(__nsh_hv166, "style", {
						width: size,
						height: size,
						objectFit: "contain"
					});
					return __nsh_hv166;
				})() : null);
				append(__nsh_hv164, __nsh_hv165);
				insert(__nsh_hv164, () => gLine(side.name, hero && !compact ? 23 : 14, ink));
				return __nsh_hv164;
			})()));
			return __nsh_hv163;
		})() : (() => {
			const __nsh_hv167 = element("text");
			prop(__nsh_hv167, "style", {
				fontWeight: "700",
				fontSize: hero ? compact ? 24 : 42 : compact ? 17 : 21,
				color: ink,
				numberOfLines: 2,
				textOverflow: "ellipsis"
			});
			insert(__nsh_hv167, () => g.title);
			return __nsh_hv167;
		})();
	}
	function label(g) {
		return [
			g.live ? "LIVE" : g.phase || g.startLabel,
			g.competition,
			g.followed ? "Following" : ""
		].filter(Boolean).join("    ·    ");
	}
	function button(id, text, run, primary = false) {
		return (() => {
			const __nsh_hv168 = element("view");
			prop(__nsh_hv168, "testID", id);
			prop(__nsh_hv168, "accessible", true);
			prop(__nsh_hv168, "role", "button");
			prop(__nsh_hv168, "accessibilityLabel", text);
			prop(__nsh_hv168, "hoverStyle", { opacity: .84 });
			prop(__nsh_hv168, "activeStyle", { opacity: .64 });
			prop(__nsh_hv168, "onPress", run);
			prop(__nsh_hv168, "style", {
				backgroundColor: primary ? mint : "#203044",
				paddingHorizontal: 16,
				height: 44,
				borderRadius: 22,
				justifyContent: "center"
			});
			const __nsh_hv169 = element("text");
			prop(__nsh_hv169, "style", {
				fontSize: 15,
				fontWeight: "700",
				color: primary ? mInk : "#FFFFFF"
			});
			insert(__nsh_hv169, text);
			append(__nsh_hv168, __nsh_hv169);
			return __nsh_hv168;
		})();
	}
	return (() => {
		const __nsh_hv170 = element("view");
		prop(__nsh_hv170, "testID", "sports-desk");
		bindProp(__nsh_hv170, "style", () => ({
			width: s.width,
			height: s.height,
			backgroundColor: mInk
		}));
		const __nsh_hv171 = element("view");
		prop(__nsh_hv171, "testID", "cinema-sports");
		prop(__nsh_hv171, "style", { flex: 1 });
		const __nsh_hv172 = element("view");
		bindProp(__nsh_hv172, "style", () => ({
			padding: compact ? 12 : 28,
			paddingTop: compact ? 12 : 32,
			paddingBottom: compact ? 14 : 44,
			gap: compact ? 9 : Math.min(95, s.height * .09),
			overflow: "hidden"
		}));
		const __nsh_hv173 = element("view");
		prop(__nsh_hv173, "accessible", false);
		prop(__nsh_hv173, "style", {
			...mFill,
			pointerEvents: "none"
		});
		const __nsh_hv174 = element("view");
		prop(__nsh_hv174, "style", {
			...mFill,
			backgroundImage: "linear-gradient(to right, #14283A 0%, #1B7565 100%)"
		});
		const __nsh_hv175 = element("view");
		prop(__nsh_hv175, "style", {
			...mFill,
			backgroundImage: "linear-gradient(to right, #090C13F7 0%, #090C13BE 44%, #090C1322 100%)"
		});
		const __nsh_hv176 = element("view");
		prop(__nsh_hv176, "style", {
			...mFill,
			backgroundImage: "linear-gradient(to bottom, #090C1300 25%, #090C13 100%)"
		});
		append(__nsh_hv173, __nsh_hv174);
		append(__nsh_hv173, __nsh_hv175);
		append(__nsh_hv173, __nsh_hv176);
		const __nsh_hv177 = element("view");
		prop(__nsh_hv177, "style", {
			flexDirection: "row",
			alignItems: "center",
			gap: 16
		});
		insert(__nsh_hv177, [() => button("sports-corner-back", "‹  Sports", s.back), () => gLine(s.games.filter((g) => g.live).length + " live", 15, mint)]);
		append(__nsh_hv172, __nsh_hv173);
		append(__nsh_hv172, __nsh_hv177);
		insert(__nsh_hv172, () => pick ? (() => {
			const __nsh_hv178 = element("view");
			prop(__nsh_hv178, "testID", "sports-focused-event");
			prop(__nsh_hv178, "style", { gap: 14 });
			const __nsh_hv179 = element("view");
			prop(__nsh_hv179, "style", {
				flexDirection: "row",
				gap: 10,
				alignItems: "center"
			});
			insert(__nsh_hv179, [() => pick.live && pick.feedCount > 0 ? button("cinema-watch", "Watch live", pick.watch, true) : null, () => button("cinema-details", "Details", pick.details, !pick.live || !pick.feedCount)]);
			append(__nsh_hv178, __nsh_hv179);
			insert(__nsh_hv178, [() => gLine(label(pick), compact ? 13 : 16, mint), () => teams(pick, true)], __nsh_hv179);
			return __nsh_hv178;
		})() : gLine("No events in this group", 18));
		const __nsh_hv180 = element("scroll");
		prop(__nsh_hv180, "style", {
			flex: 1,
			minHeight: 0
		});
		const __nsh_hv181 = element("view");
		prop(__nsh_hv181, "style", {
			gap: 10,
			padding: compact ? 10 : 24
		});
		insert(__nsh_hv181, () => rows.map((row) => (() => {
			const __nsh_hv182 = element("view");
			prop(__nsh_hv182, "style", {
				flexDirection: "row",
				gap: 10
			});
			insert(__nsh_hv182, () => Array.from({ length: cols }, (_, col) => {
				const g = s.games.find((item) => item.slotRow === row && item.slotCol === col);
				if (!g) return (() => {
					const __nsh_hv183 = element("view");
					prop(__nsh_hv183, "style", { flex: 1 });
					return __nsh_hv183;
				})();
				const r = gReveal(g.active);
				return (() => {
					const __nsh_hv184 = element("view");
					((__nsh_ho, __nsh_hk) => ref(__nsh_ho[__nsh_hk], __nsh_hv184) || (__nsh_ho[__nsh_hk] = __nsh_hv184))(r, "ref");
					bindProp(__nsh_hv184, "onLayout", () => r.onLayout);
					bindProp(__nsh_hv184, "testID", () => g.id);
					prop(__nsh_hv184, "accessible", true);
					prop(__nsh_hv184, "role", "button");
					bindProp(__nsh_hv184, "accessibilityLabel", () => g.title + ", " + label(g));
					prop(__nsh_hv184, "hoverStyle", { opacity: .84 });
					prop(__nsh_hv184, "activeStyle", { opacity: .64 });
					bindProp(__nsh_hv184, "onPress", () => g.live ? g.watch : g.details);
					bindProp(__nsh_hv184, "onLongPress", () => g.details);
					bindProp(__nsh_hv184, "onContextMenu", () => g.details);
					bindProp(__nsh_hv184, "style", () => ({
						flex: 1,
						minWidth: 0,
						minHeight: compact ? 132 : 168,
						justifyContent: "space-between",
						borderRadius: 14,
						padding: compact ? 10 : 18,
						gap: 9,
						backgroundColor: g.active ? mint : "#162030"
					}));
					insert(__nsh_hv184, [
						() => gLine(label(g), 13, g.active ? "#153932" : g.live ? mint : "#B5C4D9"),
						() => teams(g),
						() => gLine(g.feedCount ? g.feedCount + (g.feedCount === 1 ? " channel" : " channels") : "Details", 14, g.active ? "#153932" : "#BDD0DC")
					]);
					return __nsh_hv184;
				})();
			}));
			return __nsh_hv182;
		})()));
		append(__nsh_hv180, __nsh_hv181);
		append(__nsh_hv171, __nsh_hv172);
		append(__nsh_hv171, __nsh_hv180);
		append(__nsh_hv170, __nsh_hv171);
		return __nsh_hv170;
	})();
}
const sports = {
	api: 2,
	geometry: "cards",
	render: renderSports
};

//#endregion
export { api, extensionTheme, guideLayout, guideReturn, mountedGuide, mountedViews, sports, views };