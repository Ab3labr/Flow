# Home Layout Engineering - Analysis Report

## Current State Measurement

### HomeView Layout (line 71)
```tsx
<div className="flex h-[138px] gap-2 px-1">
  <div className="h-full min-w-0 flex-1">       <!-- Main content -->
    {musicActive && track ? (<MusicCard />) : (<DotMatrixClock />)}
  </div>
  <MiniBoxContainer ... />                        <!-- Mini-box -->
</div>
```

### Measured Dimensions (Tauri/window mode)
- **HOME_PANEL_WIDTH** = 540px (Notch.tsx line 69)
- **Mini-box width** = 180px (MiniBoxContainer line 90, fixed)
- **Gap** = gap-2 = 8px (Tailwind v4)
- **Horizontal padding** = px-1 = 4px total (2px each side)

### Proportions
- Main content grows via `flex-1` to fill remaining space
- Available for main: 540 - 180 - 8 = 352px (65.2%)
- Mini-box: 180px (33.3%)
- Padding: 4px (0.7%)

**Result**: Main content is disproportionately wide at 65%, mini-box feels cramped at 180px.

### Component Dimensions

#### DotMatrixClock (line 103)
- Container: `rounded-[14px] border border-[#1f1f1f] bg-[#121212] px-3`
- Padding: `px-3` = 12px total (6px each side)
- Content: Dot-matrix digits (5×7 per digit), colon, AM/PM, weekday, date
- Clock is centered via `items-center justify-center`
- **Issue**: 12px padding each side is excessive for the clock content; clock face is centered leaving empty space

#### MusicCard (line 199)
- Container: `rounded-[14px] border border-[#1f1f1f] bg-[#121212] p-2`
- Padding: `p-2` = 8px total (4px each side)
- Content: Album artwork (52×52), title, artist, source, progress bar
- **Issue**: `flex-1` grows to fill available space; when no track, card still reserves full width

#### MiniBoxContainer (line 90)
- Container: `rounded-[14px] border border-[#1f1f1f] bg-[#121212] px-2.5 pb-2 pt-1.5 w-[180px]`
- Padding: `px-2.5` = 10px horizontal, `pb-2` = 8px bottom, `pt-1.5` = 6px top
- Width: fixed 180px
- Internal: tablist (30px height) + panel area
- **Issue**: 180px is fixed; tab navigation items have inconsistent sizing

#### MiniCalendarBox (line 14)
- Grid: `grid-cols-7` with weekday labels at 9px font
- Date cells: 12×12px rounded squares
- **Issue**: Weekday labels and date grid align but feel tight; `gap-y-0` or `gap-y-0.5` with 9px text

#### MiniEventsBox (line 43)
- Layout: flex column with various text sizes
- Heading: 11px font-bold
- Event line: 13px font-semibold, 9px for time
- **Issue**: Vertical spacing is compact but reasonable; truncation may occur with long event titles

#### MiniWeatherBox (line 100)
- Layout: flex column with temperature (26px), summary, hourly forecast
- **Issue**: Temperature at 26px is large; hourly grid uses `min-w-0 flex-1` which may cause uneven column widths

#### MiniBatteryBox (line 22)
- Layout: flex column with status label (11px) and percentage (28px)
- **Issue**: Percentage at 28px is very large; minimal padding inside the 180px width

## Identified Root Causes

### 1. Main/mini-box proportional imbalance
- `flex-1` on main content grows to fill ~65% of 540px = ~352px
- Mini-box at fixed 180px feels cramped by comparison
- **Fix**: Use more balanced widths, target ~62:38 or ~64:36 ratio

### 2. Clock unused horizontal space
- DotMatrixClock is centered but card is too wide
- 12px padding (`px-3`) adds empty space on sides
- **Fix**: Reduce clock padding, allow clock to naturally center with less surrounding space

### 3. Inconsistent spacing scale
- Different components use different Tailwind padding: px-3, p-2, px-2.5
- No consistent spacing rhythm across the Home interface
- **Fix**: Establish consistent spacing scale (e.g., 4px base unit)

### 4. Mini-box internal real estate competition
- Tab navigation (30px height) + content compete within 180px width
- Tab labels and icons have inconsistent sizing between active/inactive states
- **Fix**: Harmonize tab dimensions; ensure content doesn't feel squeezed

### 5. Calendar grid could breathe
- Weekday labels at 9px with minimal gap
- Date cells at 12×12px feel small
- **Fix**: Add more deliberate vertical spacing; ensure six rows fit without clipping

### 6. Animation/Layout instability
- Multiple Motion spring configurations with different stiffness/damping
- AnimatePresence mode mixing (mode="wait" vs mode="popLayout" vs mode="pop")
- Clock useEffect re-renders on every second tick potentially triggering parent re-renders
- **Fix**: Stabilize animation ownership; isolate clock updates

### 7. MusicCard flex-1 causes layout shifts
- When track ends/starts, MusicCard grows/shrinks
- AnimatePresence with `mode="popLayout"` can cause layout thrashing
- **Fix**: Use stable outer dimensions; animate only transforms/opacity

## Proposed Changes

### A. HomeView.tsx - Balanced Proportions
- Replace `flex-1` on main content with controlled width
- Target main content ~64% (≈346px), mini-box ~36% (≈194px) of 540px
- Adjust gap to be more proportional
- Preserve music/idle toggle behavior

### B. DotMatrixClock.tsx - Tighter Clock Padding
- Reduce `px-3` to `px-1` or `px-2`
- Clock content will be more compact
- Maintain centered alignment

### C. MiniBoxContainer.tsx - Harmonized Width
- Increase mini-box from 180px to ~200px
- Adjust tab navigation and content to fit new width
- Harmonize active/inactive tab sizing

### D. MiniCalendarBox.tsx - Better Calendar Spacing
- Add `gap-y-1` instead of `gap-y-0` / `gap-y-0.5`
- Ensure six-row calendar fits without clipping
- Weekday labels with more breathing room

### E. MiniWeatherBox.tsx - Scaled Dimensions
- Reduce temperature font size from 26px to more balanced size
- Ensure hourly forecast fits within mini-box width
- Better horizontal spacing between forecast entries

### F. MiniBatteryBox.tsx - Proportional Scaling
- Reduce percentage font from 28px to ~22px
- Tighten internal spacing
- Maintain readability

### G. MusicCard.tsx - Stable Dimensions
- Keep `flex-1` but add max-width constraint
- Use layout animation only on actual mount/unmount, not on render
- Ensure album artwork and controls have comfortable minimum sizes

### H. Animation Stabilization
- Consistent easing across Motion components
- Isolate clock update re-renders
- Prevent unnecessary component remounting during mini-box switches

## Implementation Priority

1. **HomeView proportions** (most impactful - fixes the main visual imbalance)
2. **DotMatrixClock padding** (quick win - reduces unused space)
3. **MiniBoxContainer width & internal spacing** (makes mini-box feel less cramped)
4. **Mini-box component refinements** (calendar, weather, battery)
5. **MusicCard stability** (prevent layout shifts)
6. **Animation tuning** (eliminate jitter/stutter)