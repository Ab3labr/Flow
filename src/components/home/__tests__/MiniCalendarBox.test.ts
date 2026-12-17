import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  CALENDAR_ROWS,
  CALENDAR_WEEKDAYS,
  buildMonthGrid,
  padMonthGrid,
} from "../calendarGrid.ts";

describe("buildMonthGrid", () => {
  it("handles leap-year February (2024, 29 days, starts Thursday)", () => {
    const grid = buildMonthGrid(2024, 1);
    assert.deepEqual(grid.slice(0, 4), [null, null, null, null]);
    assert.equal(grid[4], 1);
    assert.equal(grid.filter((d) => d !== null).length, 29);
    assert.equal(grid.length % 7, 0);
  });

  it("handles non-leap-year February (2025, 28 days, starts Saturday)", () => {
    const grid = buildMonthGrid(2025, 1);
    assert.deepEqual(grid.slice(0, 6), [null, null, null, null, null, null]);
    assert.equal(grid[6], 1);
    assert.equal(grid.filter((d) => d !== null).length, 28);
    assert.equal(grid.length, 35);
  });

  it("handles 31-day month spanning 6 rows (March 2025)", () => {
    const grid = buildMonthGrid(2025, 2);
    assert.equal(grid.filter((d) => d !== null).length, 31);
    assert.equal(grid.length, 42);
  });

  it("handles a 30-day month (September 2025 starts Monday)", () => {
    const grid = buildMonthGrid(2025, 8);
    assert.deepEqual(grid.slice(0, 1), [null]);
    assert.equal(grid[1], 1);
    assert.equal(grid.filter((d) => d !== null).length, 30);
    assert.equal(grid.length % 7, 0);
  });

  it("handles a four-week February (2021 starts Monday)", () => {
    const grid = buildMonthGrid(2021, 1);
    assert.deepEqual(grid.slice(0, 1), [null]);
    assert.equal(grid[1], 1);
    assert.equal(grid.filter((d) => d !== null).length, 28);
    assert.equal(grid.length, 35);
  });

  it("never needs more than six week rows, so the last week cannot overflow", () => {
    for (let year = 2024; year <= 2032; year += 1) {
      for (let month = 0; month < 12; month += 1) {
        const grid = buildMonthGrid(year, month);
        assert.equal(grid.length % 7, 0);
        assert.ok(grid.length <= 42, `${year}-${month + 1} needs ${grid.length / 7} rows`);
      }
    }
  });
});

describe("padMonthGrid", () => {
  it("always reserves six rows so switching months cannot resize the card", () => {
    for (let year = 2024; year <= 2032; year += 1) {
      for (let month = 0; month < 12; month += 1) {
        const padded = padMonthGrid(buildMonthGrid(year, month));
        assert.equal(padded.length, CALENDAR_ROWS * 7, `${year}-${month + 1}`);
        assert.equal(padded.length % 7, 0);
      }
    }
  });

  it("keeps real days in place and only appends blank cells", () => {
    const february = padMonthGrid(buildMonthGrid(2025, 1)); // 35 cells
    assert.equal(february.length, 42);
    assert.equal(february[6], 1);
    assert.equal(february[33], 28);
    assert.deepEqual(february.slice(35), [null, null, null, null, null, null, null]);

    const march = padMonthGrid(buildMonthGrid(2025, 2)); // already six rows
    assert.deepEqual(march, buildMonthGrid(2025, 2));
  });

  it("never truncates a month and never exceeds six rows", () => {
    for (let month = 0; month < 12; month += 1) {
      const source = buildMonthGrid(2025, month);
      const padded = padMonthGrid(source);
      assert.ok(padded.length <= CALENDAR_ROWS * 7);
      assert.equal(padded.filter((d) => d !== null).length, source.filter((d) => d !== null).length);
    }
  });
});

describe("weekday header", () => {
  it("is Sunday-first and matches the seven date columns", () => {
    assert.deepEqual([...CALENDAR_WEEKDAYS], ["S", "M", "T", "W", "T", "F", "S"]);
    assert.equal(CALENDAR_WEEKDAYS.length, 7);
  });
});
