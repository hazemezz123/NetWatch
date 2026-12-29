import { describe, expect, test } from "bun:test";
import type { HistoryAppRecord, LiveAppSnapshot } from "../types";
import {
  DEFAULT_HISTORY_SORT,
  DEFAULT_LIVE_SORT,
  activeSpeed,
  defaultSortFor,
  filterRows,
  hasVpnTraffic,
  internetShares,
  nextSort,
  rowsFromHistory,
  rowsFromLive,
  shareBarPercent,
  sortRows,
  topConsumer,
  totalExternal,
  totalInternet,
  totalLocal,
  totalVpn,
  type AppRow,
} from "./rows";

function row(partial: Partial<AppRow> & { key: string; name: string }): AppRow {
  return {
    exePath: `c:\\apps\\${partial.name}`,
    hasIcon: true,
    internetRx: 0,
    internetTx: 0,
    localRx: 0,
    localTx: 0,
    vpnRx: 0,
    vpnTx: 0,
    rxSpeedBps: 0,
    txSpeedBps: 0,
    vpnRxSpeedBps: 0,
    vpnTxSpeedBps: 0,
    ...partial,
  };
}

const liveSnapshots: LiveAppSnapshot[] = [
  {
    app_name: "chrome.exe",
    exe_path: "c:\\apps\\chrome.exe",
    internet_rx_bytes: 1000,
    internet_tx_bytes: 200,
    local_rx_bytes: 10,
    local_tx_bytes: 5,
    vpn_rx_bytes: 300,
    vpn_tx_bytes: 40,
    rx_speed_bps: 100,
    tx_speed_bps: 40,
    vpn_rx_speed_bps: 25,
    vpn_tx_speed_bps: 5,
  },
];

const historyRecords: HistoryAppRecord[] = [
  {
    exe_key: "c:\\apps\\chrome.exe",
    display_name: "chrome.exe",
    exe_path: "c:\\apps\\chrome.exe",
    has_icon: true,
    internet_rx: 500,
    internet_tx: 100,
    local_rx: 20,
    local_tx: 10,
    vpn_rx: 70,
    vpn_tx: 30,
  },
];

describe("row mapping", () => {
  test("rowsFromLive maps snapshots with exe_path as key, VPN fields, and live icon eligibility", () => {
    expect(rowsFromLive(liveSnapshots)).toEqual([
      {
        key: "c:\\apps\\chrome.exe",
        name: "chrome.exe",
        exePath: "c:\\apps\\chrome.exe",
        hasIcon: true,
        internetRx: 1000,
        internetTx: 200,
        localRx: 10,
        localTx: 5,
        vpnRx: 300,
        vpnTx: 40,
        rxSpeedBps: 100,
        txSpeedBps: 40,
        vpnRxSpeedBps: 25,
        vpnTxSpeedBps: 5,
      },
    ]);
  });

  test("rowsFromHistory maps records with exe_key as key, VPN fields, and respects has_icon", () => {
    const rows = rowsFromHistory(historyRecords);
    expect(rows).toEqual([
      {
        key: "c:\\apps\\chrome.exe",
        name: "chrome.exe",
        exePath: "c:\\apps\\chrome.exe",
        hasIcon: true,
        internetRx: 500,
        internetTx: 100,
        localRx: 20,
        localTx: 10,
        vpnRx: 70,
        vpnTx: 30,
        rxSpeedBps: 0,
        txSpeedBps: 0,
        vpnRxSpeedBps: 0,
        vpnTxSpeedBps: 0,
      },
    ]);

    const noIcon = rowsFromHistory([{ ...historyRecords[0]!, has_icon: false }]);
    expect(noIcon[0]!.hasIcon).toBe(false);
  });

  test("totals helpers keep direct Internet separate from VPN and expose combined external totals", () => {
    const r = row({
      key: "k",
      name: "a",
      internetRx: 10,
      internetTx: 5,
      localRx: 3,
      localTx: 2,
      vpnRx: 100,
      vpnTx: 20,
      rxSpeedBps: 7,
      txSpeedBps: 4,
      vpnRxSpeedBps: 30,
      vpnTxSpeedBps: 6,
    });
    expect(totalInternet(r)).toBe(15);
    expect(totalLocal(r)).toBe(5);
    expect(totalVpn(r)).toBe(120);
    expect(totalExternal(r)).toBe(135);
    expect(activeSpeed(r)).toBe(47);
    expect(hasVpnTraffic(r)).toBe(true);
    expect(hasVpnTraffic(row({ key: "plain", name: "plain.exe", internetRx: 50 }))).toBe(false);
  });
});

describe("filterRows", () => {
  const rows = [
    row({ key: "c:\\chrome.exe", name: "chrome.exe", exePath: "c:\\apps\\chrome.exe", internetRx: 1000 }),
    row({
      key: "c:\\explorer.exe",
      name: "explorer.exe",
      exePath: "c:\\windows\\explorer.exe",
      localRx: 500,
    }),
    row({ key: "c:\\game.exe", name: "game.exe", exePath: "d:\\games\\game.exe", internetTx: 900 }),
  ];

  test("hides local-only apps by default", () => {
    expect(filterRows(rows, "", false).map((r) => r.name)).toEqual(["chrome.exe", "game.exe"]);
  });

  test("includes local-only apps when toggled on", () => {
    expect(filterRows(rows, "", true).map((r) => r.name)).toEqual([
      "chrome.exe",
      "explorer.exe",
      "game.exe",
    ]);
  });

  test("matches name or path case-insensitively", () => {
    expect(filterRows(rows, "CHROME", false).map((r) => r.name)).toEqual(["chrome.exe"]);
    expect(filterRows(rows, "windows", true).map((r) => r.name)).toEqual(["explorer.exe"]);
    expect(filterRows(rows, "d:\\games", true).map((r) => r.name)).toEqual(["game.exe"]);
    // Local-only explorer is still hidden if the toggle is off.
    expect(filterRows(rows, "explorer", false)).toEqual([]);
    expect(filterRows(rows, "  game  ", false).map((r) => r.name)).toEqual(["game.exe"]);
    expect(filterRows(rows, "no-such-app", true)).toEqual([]);
  });

  test("treats VPN-tunneled apps as non-local-only even with no direct Internet bytes", () => {
    const vpnOnly = row({
      key: "c:\\vpn.exe",
      name: "vpn.exe",
      localRx: 100,
      vpnRx: 500,
    });
    const localOnly = row({ key: "c:\\local.exe", name: "local.exe", localRx: 500 });

    expect(filterRows([vpnOnly, localOnly], "", false).map((r) => r.name)).toEqual(["vpn.exe"]);
    expect(filterRows([vpnOnly, localOnly], "", true).map((r) => r.name)).toEqual([
      "vpn.exe",
      "local.exe",
    ]);
  });
});

describe("sorting", () => {
  const rows = [
    row({ key: "b", name: "bravo.exe", internetRx: 100, internetTx: 100, rxSpeedBps: 5, txSpeedBps: 500, localRx: 20 }),
    row({ key: "a", name: "alpha.exe", internetRx: 300, internetTx: 0, rxSpeedBps: 150, txSpeedBps: 10, localRx: 5 }),
    row({ key: "c", name: "charlie.exe", internetRx: 0, internetTx: 50, rxSpeedBps: 100, txSpeedBps: 100, localRx: 50 }),
  ];

  test("defaults: live by active speed desc, history by total Internet desc", () => {
    expect(DEFAULT_LIVE_SORT).toEqual({ key: "speed", dir: "desc" });
    expect(DEFAULT_HISTORY_SORT).toEqual({ key: "totalInternet", dir: "desc" });
    expect(defaultSortFor("live")).toEqual(DEFAULT_LIVE_SORT);
    expect(defaultSortFor("history")).toEqual(DEFAULT_HISTORY_SORT);
  });

  test("live default sorts by rx+tx speed descending", () => {
    // b: 5+500=505, c: 100+100=200, a: 150+10=160
    expect(sortRows(rows, DEFAULT_LIVE_SORT, "live").map((r) => r.key)).toEqual(["b", "c", "a"]);
  });

  test("history default sorts by internet total descending", () => {
    // a: 300, b: 200, c: 50
    expect(sortRows(rows, DEFAULT_HISTORY_SORT, "history").map((r) => r.key)).toEqual(["a", "b", "c"]);
  });

  test("down and up columns use speeds in live mode and byte totals in history mode", () => {
    expect(sortRows(rows, { key: "down", dir: "desc" }, "live").map((r) => r.key)).toEqual(["a", "c", "b"]);
    expect(sortRows(rows, { key: "down", dir: "desc" }, "history").map((r) => r.key)).toEqual(["a", "b", "c"]);
    expect(sortRows(rows, { key: "up", dir: "desc" }, "live").map((r) => r.key)).toEqual(["b", "c", "a"]);
    expect(sortRows(rows, { key: "up", dir: "desc" }, "history").map((r) => r.key)).toEqual(["b", "c", "a"]);
  });

  test("totalInternet always uses byte totals and local uses local byte totals", () => {
    expect(sortRows(rows, { key: "totalInternet", dir: "desc" }, "live").map((r) => r.key)).toEqual(["a", "b", "c"]);
    expect(sortRows(rows, { key: "local", dir: "desc" }, "live").map((r) => r.key)).toEqual(["c", "b", "a"]);
    expect(sortRows(rows, { key: "local", dir: "asc" }, "history").map((r) => r.key)).toEqual(["a", "b", "c"]);
  });

  test("sorting uses combined external (direct + VPN) speeds and bytes", () => {
    const vpnRows = [
      row({ key: "direct", name: "direct.exe", internetRx: 500, internetTx: 100, rxSpeedBps: 100, txSpeedBps: 50 }),
      row({
        key: "tunnel",
        name: "tunnel.exe",
        internetRx: 10,
        internetTx: 5,
        vpnRx: 400,
        vpnTx: 50,
        rxSpeedBps: 10,
        txSpeedBps: 5,
        vpnRxSpeedBps: 200,
        vpnTxSpeedBps: 20,
      }),
    ];
    // Live combined speeds: tunnel 235 > direct 150.
    expect(sortRows(vpnRows, DEFAULT_LIVE_SORT, "live").map((r) => r.key)).toEqual(["tunnel", "direct"]);
    // History combined totals: direct 600 > tunnel 465.
    expect(sortRows(vpnRows, DEFAULT_HISTORY_SORT, "history").map((r) => r.key)).toEqual(["direct", "tunnel"]);
    // Down: live tunnel 210 > direct 100; history direct 500 > tunnel 410.
    expect(sortRows(vpnRows, { key: "down", dir: "desc" }, "live").map((r) => r.key)).toEqual(["tunnel", "direct"]);
    expect(sortRows(vpnRows, { key: "down", dir: "desc" }, "history").map((r) => r.key)).toEqual(["direct", "tunnel"]);
    // Up: live direct 50 > tunnel 25; history direct 100 > tunnel 55.
    expect(sortRows(vpnRows, { key: "up", dir: "desc" }, "live").map((r) => r.key)).toEqual(["direct", "tunnel"]);
    expect(sortRows(vpnRows, { key: "up", dir: "desc" }, "history").map((r) => r.key)).toEqual(["direct", "tunnel"]);
  });

  test("sorting by app is case-insensitive and ties fall back to name then key", () => {
    expect(sortRows(rows, { key: "app", dir: "asc" }, "live").map((r) => r.name)).toEqual([
      "alpha.exe",
      "bravo.exe",
      "charlie.exe",
    ]);
    expect(sortRows(rows, { key: "app", dir: "desc" }, "live").map((r) => r.name)).toEqual([
      "charlie.exe",
      "bravo.exe",
      "alpha.exe",
    ]);

    const ties = [
      row({ key: "z", name: "Same.exe", internetRx: 10 }),
      row({ key: "a", name: "alpha.exe", internetRx: 10 }),
      row({ key: "m", name: "Beta.exe", internetRx: 10 }),
    ];
    expect(sortRows(ties, { key: "totalInternet", dir: "desc" }, "history").map((r) => r.key)).toEqual([
      "a",
      "m",
      "z",
    ]);
  });

  test("does not mutate the input array", () => {
    const copy = [...rows];
    sortRows(rows, { key: "down", dir: "desc" }, "live");
    expect(rows).toEqual(copy);
  });

  test("nextSort flips the same column and picks natural default directions otherwise", () => {
    expect(nextSort({ key: "totalInternet", dir: "desc" }, "totalInternet")).toEqual({
      key: "totalInternet",
      dir: "asc",
    });
    expect(nextSort({ key: "totalInternet", dir: "asc" }, "totalInternet")).toEqual({
      key: "totalInternet",
      dir: "desc",
    });
    expect(nextSort({ key: "totalInternet", dir: "desc" }, "down")).toEqual({ key: "down", dir: "desc" });
    expect(nextSort({ key: "down", dir: "desc" }, "app")).toEqual({ key: "app", dir: "asc" });
    expect(nextSort({ key: "app", dir: "asc" }, "local")).toEqual({ key: "local", dir: "desc" });
  });
});

describe("topConsumer and internetShares", () => {
  const rows = [
    row({ key: "a", name: "alpha.exe", internetRx: 300, internetTx: 100 }),
    row({ key: "b", name: "bravo.exe", internetRx: 100, internetTx: 100 }),
    row({ key: "c", name: "charlie.exe", localRx: 999 }),
  ];

  test("topConsumer picks the largest direct internet total and ignores zero-internet apps", () => {
    expect(topConsumer(rows)).toEqual({ key: "a", name: "alpha.exe", total: 400 });
    expect(topConsumer([])).toBeNull();
    expect(topConsumer([row({ key: "x", name: "local.exe", localRx: 10 })])).toBeNull();

    // VPN-only traffic does not distort the direct-Internet KPI ranking.
    const withVpn = [
      row({ key: "direct", name: "direct.exe", internetRx: 100 }),
      row({ key: "vpn", name: "vpn.exe", vpnRx: 10_000 }),
    ];
    expect(topConsumer(withVpn)).toEqual({ key: "direct", name: "direct.exe", total: 100 });
  });

  test("internetShares returns each app's fraction of total external bytes", () => {
    const shares = internetShares(rows);
    expect(shares.get("a")).toBeCloseTo(400 / 600, 10);
    expect(shares.get("b")).toBeCloseTo(200 / 600, 10);
    expect(shares.get("c")).toBe(0);

    const zero = internetShares([row({ key: "x", name: "local.exe", localRx: 10 })]);
    expect(zero.get("x")).toBe(0);

    const withVpn = internetShares([
      row({ key: "direct", name: "direct.exe", internetRx: 100 }),
      row({ key: "tunnel", name: "tunnel.exe", vpnRx: 300 }),
    ]);
    expect(withVpn.get("direct")).toBeCloseTo(0.25, 10);
    expect(withVpn.get("tunnel")).toBeCloseTo(0.75, 10);
  });

  test("shareBarPercent clamps bar widths to 0–100 with a 3% minimum for positive shares", () => {
    expect(shareBarPercent(0)).toBe(0);
    expect(shareBarPercent(-0.5)).toBe(0);
    expect(shareBarPercent(Number.NaN)).toBe(0);
    expect(shareBarPercent(0.0001)).toBe(3);
    expect(shareBarPercent(0.5)).toBe(50);
    expect(shareBarPercent(1)).toBe(100);
    expect(shareBarPercent(1.75)).toBe(100);
  });
});
