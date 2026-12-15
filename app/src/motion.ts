// Motion tokens (`docs/native-design-plan.md` §5.1): hover 120ms, press 80ms,
// page/popover 160ms, one decelerating curve; every transition turns off under
// reduced motion.
export const MOTION_EASING = "cubic-bezier(0.2, 0, 0, 1)";
export const MOTION_HOVER_MS = 120;
export const MOTION_PRESS_MS = 80;
export const MOTION_PAGE_MS = 160;
export const MOTION_POPOVER_MS = 160;

const EASE_CLASS = `ease-[${MOTION_EASING.replace(/ /g, "")}]`;

/** Color/background transitions for hoverable, pressable controls and rows. */
export const MOTION_INTERACTIVE_CLASS =
  `transition-colors duration-[120ms] ${EASE_CLASS} active:duration-[80ms] motion-reduce:transition-none`;

/** Opacity transitions (hover-revealed controls, tooltip bubbles). */
export const MOTION_OPACITY_CLASS =
  `transition-opacity duration-[120ms] ${EASE_CLASS} motion-reduce:transition-none`;

/** Sliding indicators and switch thumbs (translate/rotate). */
export const MOTION_SLIDE_CLASS =
  `transition-transform duration-[160ms] ${EASE_CLASS} motion-reduce:transition-none`;

/** Floating layers: dropdowns and tooltip bubbles fade and slide 4px in 160ms. */
export const MOTION_POPOVER_CLASS =
  `transition duration-[160ms] ${EASE_CLASS} motion-reduce:transition-none`;
export const MOTION_POPOVER_STARTING_CLASS = "opacity-0 -translate-y-1";
