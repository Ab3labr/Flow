export function buildMonthGrid(year: number, month: number): (number | null)[] {
  const firstDay = new Date(year, month, 1).getDay();
  const daysInMonth = new Date(year, month + 1, 0).getDate();
  const cells: (number | null)[] = [
    ...Array.from({ length: firstDay }, () => null),
    ...Array.from({ length: daysInMonth }, (_, i) => i + 1),
  ];
  while (cells.length % 7 !== 0) {
    cells.push(null);
  }
  return cells;
}

/** Sunday-first single-letter labels; index matches the grid column. */
export const CALENDAR_WEEKDAYS = ["S", "M", "T", "W", "T", "F", "S"] as const;

/** Six rows are always reserved so a month never changes the card's height. */
export const CALENDAR_ROWS = 6;

/**
 * Pad a month grid to the fixed six rows the mini calendar renders. The
 * padding cells are blank, so a five-week month keeps the same row rhythm as
 * a six-week month and switching months can never resize the card.
 */
export function padMonthGrid(cells: (number | null)[]): (number | null)[] {
  const target = CALENDAR_ROWS * 7;
  if (cells.length >= target) return cells.slice(0, target);
  return [...cells, ...Array.from({ length: target - cells.length }, () => null)];
}
