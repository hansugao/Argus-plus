// Exercise the native host on a Mac with a fixture and a private test identity.
// Usage: node scripts/smoke-macos.mjs [path/to/argus] [--layout]
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, readdirSync, readFileSync, rmSync } from "node:fs";
import { resolve } from "node:path";
import { createInterface } from "node:readline";
import { t } from "./lib/console-language.mjs";

const root = resolve(import.meta.dirname, "..");
const args = process.argv.slice(2);
const executable = resolve(args.find(arg => arg !== "--layout") ?? resolve(root, "target/debug/argus"));
const data = mkdtempSync("/private/tmp/argus-ui-");
const fixture = resolve(root, "tools/window-probe/fixtures/desktop.json");
const id = `dev.argus.taskmanager.test.ui-${process.pid}`;
const child = spawn(executable, ["--test", "--hidden", "--identifier", id, "--control-stdin", "--fixture", fixture,
  "--page", "processes", "--width", "640", "--height", "480"], {
  cwd: root, env: { ...process.env, ARGUS_TEST_DATA_ROOT: data, ARGUS_LOCALE: "en-US" }, stdio: ["pipe", "pipe", "inherit"],
});
const exit = once(child, "close");
const lines = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
const send = (control) => child.stdin.write(JSON.stringify(control) + "\n");
let checks = 0;
async function waitFor(event, label) {
  const limit = setTimeout(() => child.kill(), 30000);
  try {
    for (;;) {
      const { value, done } = await lines.next();
      assert(!done, `no ${event} for ${label}`);
      if (!value.startsWith("{")) continue;
      const row = JSON.parse(value);
      if (row.event === event && row.label === label) return row;
    }
  } finally {
    clearTimeout(limit);
  }
}

async function inspect(control) {
  const label = `mac-${++checks}`;
  send(control);
  send({ settle: label, within: 5000 });
  assert.equal((await waitFor("ui-settled", label)).settled, true, label);
  send({ inspectLayout: label });
  return waitFor("ui-layout", label);
}

async function audit(label, extraWindows = 0) {
  // The first frame lays out the new view. Inspect the next one with its
  // measured bounds, like the window probe does after a visible view settles.
  for (const pass of ["measure", "check"]) {
    const id = label + "-" + pass;
    send({ inspectText: id });
    const frame = await waitFor("ui-text", id);
    assert.equal(frame.missing, 0, id);
    const main = frame.windows.find(w => w.main);
    assert.ok(main?.texts > 0, id);
    if (pass === "check") {
      if (extraWindows) {
        const others = frame.windows.filter(w => !w.main);
        assert.equal(others.length, extraWindows, id);
        for (const other of others) {
          assert.ok(other.texts > 0, id);
          assert.deepEqual(other.findings.filter(f => f.kind !== "truncated"), [], id + " " + other.title);
        }
      }
      const problems = main.findings.filter(f => f.kind !== "truncated" ||
        f.key?.startsWith("processes.featured.") || f.key?.startsWith("components.tray.closeQuit.") ||
        f.key === "settings.about.links.website.title");
      assert.deepEqual(problems, [], id + " " + JSON.stringify(problems));
    }
  }
}

async function checkHistory() {
  // Draw the fixture so the hidden window has a hit target for the chart.
  await inspect({ page: "history", motion: "off", uiMotion: "off", pointerOutside: true });
  await audit("history");
  const plot = { x: 345, y: 256 };
  for (const type of ["move", "down", "up"]) await inspect({ mouse: { type, ...plot } });
  await audit("history-moment");
  const key = async stroke => (await inspect({ keys: [stroke] })).history;
  const first = await key("down");
  assert.ok(first.tableSelected && first.tableFocused);
  await audit("history-selected");
  const next = await key("down");
  assert.ok(next.tableSelected && next.tableSelected !== first.tableSelected);
  assert.equal((await key("up")).tableSelected, first.tableSelected);

  // A full-range chart has nowhere to pan. Narrow it around the pointer first.
  const span = ({ view }) => view[1] - view[0];
  const live = await key("end");
  assert.equal(live.follow, true);
  await audit("history-live");
  await inspect({ pinch: { ...plot, delta: 0, phase: "started" } });
  const zoom = (await inspect({ pinch: { ...plot, delta: 0.25 } })).history;
  await inspect({ pinch: { ...plot, delta: 0, phase: "ended" } });
  assert.ok(!zoom.follow && span(zoom) < span(live));
  const latest = await key("end");
  await audit("history-zoom");
  await inspect({ wheel: { ...plot, pixels: 0, phase: "started" } });
  const pan = (await inspect({ wheel: { ...plot, pixelsX: 100, pixels: 4 } })).history;
  await inspect({ wheel: { ...plot, pixels: 0, phase: "ended" } });
  assert.ok(!pan.follow && pan.view[0] < latest.view[0]);
  assert.equal(span(pan), span(latest));
  assert.equal((await key("end")).follow, true);

  // A live row stays under the pointer as readings change. Leaving the
  // window directly (without a final mouse move) must release it on Mac.
  const preference = { "tableSort.history": { id: "cpu", desc: true }, holdOrderOnHover: true };
  const refresh = async entries => {
    const processes = entries.map(([name, pid, cpu]) => ({ name, pid, createTime: 1, cpu }));
    const sample = { set: { "/processes": processes, "/system/processCount": processes.length } };
    await inspect({ sample });
    await inspect({ preference });
    await audit("history-order-" + checks);
    return (await inspect({ passive: true })).history;
  };
  await inspect({ pointerOutside: true });
  const sorted = await refresh([["Editor", 110, 8], ["Reader", 111, 6], ["Worker", 112, 4]]);
  assert.deepEqual(sorted.tableGroups, ["Editor", "Reader", "Worker"]);
  assert.equal(sorted.heldOrder, false);
  // Scroll the narrow fixture to the table before moving into its rows.
  await inspect({ wheel: { x: 616, y: 176, pixels: -850, pixelsX: 0 } });
  await audit("history-bottom");
  await inspect({ pointer: { at: "history-columns", dx: -128, dy: 85, event: "hover" } });
  await audit("history-hover");
  const held = await refresh([["Editor", 110, 1], ["Worker", 112, 6], ["Player", 113, 9]]);
  assert.deepEqual(held.tableGroups, ["Editor", "Worker", "Player"]);
  assert.equal(held.heldOrder, true);
  await inspect({ mouse: { type: "exit", x: -12, y: 363 }, passive: true });
  await audit("history-order-released");
  const released = await inspect({ passive: true });
  assert.deepEqual(released.history.tableGroups, ["Player", "Worker", "Editor"]);
  assert.equal(released.history.heldOrder, false);
}

async function checkOverview() {
  await inspect({ page: "processes", query: "", details: "closed", language: "en-US", dismiss: true,
    motion: "off", uiMotion: "off", navPosition: "top", preference: { vitalsMode: "show" } });
  await audit("overview");
  const before = (await inspect({ passive: true })).vitals;
  assert.ok(before.targetVisible && before.height > 66);
  const drag = async (at, delta) => {
    await inspect({ pointer: { at, event: "down" } });
    // A hidden window installs capture listeners on the next offscreen frame.
    await audit(at + "-pressed");
    await inspect({ pointer: { event: "move", ...delta } });
    await audit(at + "-moving");
    return inspect({ pointer: { event: "up", ...delta } });
  };
  await drag("vitals-splitter", { dy: -22 });
  await audit("overview-shorter");
  const smaller = (await inspect({ pointerOutside: true })).vitals;
  assert.ok(smaller.target < before.target && smaller.target > 0 && smaller.settled, JSON.stringify({ before, smaller }));
  await drag("vitals-splitter", { dy: -180 });
  await audit("overview-hidden");
  assert.equal((await inspect({ passive: true })).vitals.targetVisible, false);
  await inspect({ clickAnchor: "status-uptime" });
  send({ inspectMenu: "status-uptime" });
  const menu = (await waitFor("ui-menu", "status-uptime")).state;
  assert.ok(menu.open);
  const status = JSON.parse(readFileSync(resolve(root, "locales/en-US/shell.json"), "utf8")).status;
  assert.equal(menu.items[0], status.boot);
  assert.ok(menu.items.includes(status.threads) && !menu.items.includes(status.handles));
  await inspect({ keys: ["escape"] });
  await inspect({ navPosition: "side", navExpanded: true, preference: { vitalsMode: "auto" } });
  await audit("side-navigation");
  const expanded = (await inspect({ passive: true })).sideNav;
  assert.ok(expanded.visible && expanded.expanded);
  await drag("nav-splitter", { dx: -200 });
  await audit("side-navigation-collapsed");
  const collapsed = (await inspect({ passive: true })).sideNav;
  assert.ok(collapsed.visible && !collapsed.expanded && collapsed.width < expanded.width);
  await drag("nav-splitter", { dx: 130 });
  await audit("side-navigation-reopened");
  assert.ok((await inspect({ passive: true })).sideNav.expanded);
  await inspect({ navPosition: "top", pointerOutside: true });
}

async function checkLanguagePlugin() {
  const file = resolve(root, "tools/window-probe/fixtures/language-plugin.argusplugin");
  await inspect({ page: "settings", settingsSection: "language", language: "en-US",
    formValues: { settingsSearch: "" }, pointerOutside: true });
  await audit("plugins-settings");
  const until = async (stage, ready, limit = 4000) => {
    const end = Date.now() + limit;
    do {
      const layout = await inspect({ passive: true });
      if (ready(layout)) return layout;
      await new Promise(resolve => setTimeout(resolve, 100));
    } while (Date.now() < end);
    assert.fail("plugin " + stage);
  };
  await inspect({ languagePlugin: { add: file } });
  await until("confirmation", l => l.dialog?.kind === "confirm");
  await audit("plugin-ask");
  await inspect({ keys: ["enter"] });
  const trial = (await until("trial", l => l.languagePlugins?.trial && l.languagePlugins.listed?.length)).languagePlugins;
  assert.equal(trial.shown.id, "contoso.sample");
  assert.equal(trial.listed[0].refused, 1);
  assert.equal(trial.listed[0].stale, 1);
  await audit("plugin-preview");
  if (args.includes("--layout")) {
    // Unattended previews must restore the previous language.
    await new Promise(resolve => setTimeout(resolve, 15100));
  } else {
    await inspect({ keys: ["escape"] });
  }
  await until("restore", l => !l.dialog && !l.languagePlugins.trial && !l.languagePlugins.shown);
  await inspect({ languagePlugin: { follow: file } });
  await until("live preview", l => l.languagePlugins?.following === "shown");
}

async function checkProcessFeatures(original) {
  const { snapshot } = JSON.parse(readFileSync(fixture, "utf8"));
  const labels = file => JSON.parse(readFileSync(resolve(root, "locales/en-US", file + ".json"), "utf8"));
  const { column, columns, section, total, netRates } = labels("processes");
  const missingValue = labels("format").missing;
  const getColumns = async label => {
    send({ inspectColumns: label });
    return (await waitFor("ui-process-columns", label)).state;
  };
  const getMenu = async label => {
    send({ inspectMenu: label });
    return (await waitFor("ui-menu", label)).state;
  };
  const key = (...keys) => inspect({ keys });
  const rows = [
    { name: "Editor", userName: "Morgan", appWindow: true, appId: "editor", listedApp: true,
      architecture: "arm64", cpu: 25, diskRead: 1024, netReceived: 5000000, netLoopbackSent: 2048, netLoopbackReceived: 1024 },
    { name: "Editor Helper", userName: "Morgan", appId: "editor", architecture: "x64",
      commandLine: "run --port 4200", cpu: 8, diskWrite: 3072, netSent: 1250000, netLoopbackSent: 0, netLoopbackReceived: 0 },
    { name: "Worker", userName: "Alex", architecture: "arm64", cpu: 12 },
    { name: "Daemon", userName: "root", elevated: true, windowsProcess: true, windowsCore: true, cpu: 4 },
  ].map((row, i) => ({ pid: 3000000200 + i, createTime: 100 + i, ...row }));
  const set = {
    "/processes": rows, "/system/processCount": rows.length,
    "/hardware/disks/0/active": 80, "/hardware/nics/0/info/linkSpeed": 100000000,
  };
  const sort = key => ({ key, desc: true });
  const selected = ["name", "userName", "disk", "diskRead", "diskWrite", "netLoopback", "net"];
  const list = await inspect({
    page: "processes", view: "list", language: "en-US", details: "closed", query: "", pointerOutside: true, sample: { set },
    preference: { processSort: sort("cpu"), groupByUser: "off", groupByType: "auto", processColumns: { selected, order: selected } },
  });
  assert.deepEqual(list.typeGroups.headings, []);
  const grouped = await inspect({ preference: { groupByType: "on" } });
  assert.deepEqual(grouped.typeGroups.headings.map(h => h.title), [section.apps, section.background, section["windows@mac"]]);
  assert.deepEqual(grouped.processTree.titles.filter(name => rows.some(r => r.name === name)),
    ["Editor", "Worker", "Editor Helper", "Daemon"]);
  const apps = await inspect({ view: "apps" });
  assert.deepEqual(apps.typeGroups.headings.map(h => h.count), [1, 1, 1]);
  await audit("process-counts");
  const counts = (await getColumns("process-counts")).totals.name;
  assert.ok(counts.includes(total.other.replace("{count}", "4")) && counts.includes(section.entries.other.replace("{count}", "3")), counts);

  // A folded last category must not make Shift extend from the bottom to the top.
  await inspect({ view: "list" });
  const folded = await inspect({ foldRow: grouped.processTree.visibleRows - 2 });
  assert.equal(folded.typeGroups.headings.at(-1).expanded, false);
  for (const stroke of ["shift-down", "shift-pagedown"]) {
    const edge = await key("end", stroke);
    assert.equal(edge.selectedRow, "Editor Helper");
    assert.deepEqual(edge.pickedRows, []);
  }
  await inspect({ foldRow: folded.processTree.visibleRows - 1 });
  const sorted = await inspect({ preference: { groupByType: "off", processSort: { key: "userName", desc: false } } });
  assert.deepEqual(sorted.typeGroups.headings, []);
  assert.equal(sorted.processTree.titles[0], "Worker");
  const search = async query => (await inspect({ query })).visibility.pids;
  assert.deepEqual(await search('user:morgan cmd:"port 4200" | user:root elevated:true'), [rows[1].pid, rows[3].pid]);
  assert.deepEqual(await search("pid:300000020 arch:arm64"), [rows[0].pid, rows[2].pid]);
  await inspect({ query: "arch:" });
  const focused = await key("cmd-f", "right");
  assert.equal(focused.keyboardFocus, "titleSearch");
  await audit("process-search-completion");
  const completed = await key("down", "tab");
  assert.equal(completed.keyboardFocus, "titleSearch");
  assert.deepEqual(completed.visibility.pids, [rows[0].pid, rows[2].pid]);
  assert.deepEqual((await key("cmd-z")).visibility.pids, rows.map(row => row.pid));
  assert.deepEqual((await key("cmd-shift-z")).visibility.pids, completed.visibility.pids);
  assert.equal((await key("escape")).keyboardFocus, "titleSearch");
  assert.equal((await key("escape")).keyboardFocus, "page");

  const byDisk = await inspect({ preference: { processSort: sort("disk") } });
  assert.deepEqual(byDisk.processTree.titles.slice(0, 2), ["Editor Helper", "Editor"]);
  await audit("process-resource-columns");
  const defaults = await getColumns("process-rates");
  assert.equal(defaults.totals.disk, "4 KB/s");
  assert.equal(defaults.totals.netLoopback, "3 KB/s");
  await inspect({ headerMenu: "diskRead" });
  await key("down", "down", "down", "enter");
  const units = await getMenu("disk-units");
  assert.equal(units.focus.in, "tab");
  assert.equal(units.focus.item.label, column.disk.label);
  assert.deepEqual(units.submenuItems.map(item => item.checked), [false, true]);
  assert.equal(units.submenuItems[0].label, columns.percentages);
  await key("down", "enter");
  await inspect({ query: "name:Helper" });
  await audit("disk-percentages");
  const scaled = await getColumns("disk-percentages");
  assert.equal(scaled.preferences.resources.disk, true);
  assert.equal(scaled.preferences.resources.net, false);
  assert.deepEqual([scaled.totals.disk, scaled.totals.diskRead, scaled.totals.diskWrite], ["80%", "≈20%", "≈60%"]);
  // Even when filtered, network usage is based on the whole link. The
  // separate loopback column has no link capacity and keeps its own units.
  await inspect({ headerMenu: "net" });
  await key("down", "down", "down", "enter", "down", "enter");
  await audit("network-percentages");
  const network = await getColumns("network-percentages");
  assert.equal(network.preferences.resources.net, true);
  assert.equal(network.totals.net, "≈50%");
  assert.equal(network.totals.netLoopback, "3 KB/s");
  // The compact toolbar and the wide one do not have the same More menu.
  // Find the export action by its localized name, then reach it by keyboard.
  await inspect({ clickAnchor: "toolbar-more" });
  const more = await getMenu("process-export");
  const exportCsv = labels("shell").more.exportCsv;
  const items = more.items.filter((label, i) => label && !more.disabled[i]);
  const steps = items.indexOf(exportCsv) - items.indexOf(more.focus.item?.label);
  assert.ok(items.includes(exportCsv) && steps >= 0);
  const { tableCsv } = await key(...Array(steps).fill("down"), "enter");
  const exported = ["Editor Helper", "Morgan", "≈60%", missingValue, "≈60%", "0", "≈10%"];
  assert.deepEqual(tableCsv.content.trim().split("\r\n").slice(1), [exported.join(",")]);
  await inspect({ selectRow: 0 });
  const copied = await key("cmd-shift-c");
  const field = (name, value) => labels("details").copy.field.replace("{name}", name).replace("{value}", value);
  assert.ok(copied.lastCopy.includes("Editor Helper"));
  assert.ok(copied.lastCopy.includes(field(column.disk.label, "3 KB/s")));
  assert.ok(copied.lastCopy.includes(field(column.netLoopback.label,
    netRates.replace("{sent}", "0 KB/s").replace("{received}", "0 KB/s"))));
  await inspect({ query: "", sample: { set: {
    "/processes": rows.map(({ name, pid, createTime }) => ({ name, pid, createTime })),
    "/hardware/disks": [], "/hardware/nics": [],
  } } });
  await audit("missing-network-and-disk");
  const missing = await getColumns("missing-loopback");
  assert.equal(missing.totals.netLoopback, missingValue);
  assert.equal(missing.totals.disk, missingValue);
  assert.equal(missing.totals.net, missingValue);
  await inspect({
    query: "", details: "closed", pointerOutside: true,
    preference: { processSort: sort("cpu"), groupByType: "auto", groupByUser: "auto", processColumns: null },
    sample: { set: {
      "/processes": original, "/system/processCount": original.length,
      "/hardware/disks": snapshot.hardware.disks, "/hardware/nics": snapshot.hardware.nics,
    } },
  });
}

async function checkListSearch() {
  const original = JSON.parse(readFileSync(fixture, "utf8"));
  const toggleFirst = async page => {
    await audit(page + "-row");
    const click = async () => {
      await inspect({ pointer: { at: "row:0", event: "down" } });
      return (await inspect({ pointer: { event: "up" } })).selectedRow;
    };
    assert.ok(await click(), page);
    // A hidden window only rebuilds the row's selected hit target on demand.
    await audit(page + "-selected");
    assert.equal(await click(), null, page);
    await inspect({ query: "", pointerOutside: true });
  };
  const services = [
    { name: "system/org.example.backup", displayName: "Backup", account: "root", state: "running", startType: "auto" },
    { name: "gui/501/org.example.sync", displayName: "Sync", state: "stopped", startType: "manual" },
  ];
  const startup = [
    { id: "daemon|org.example.backup", name: "Backup", location: "daemon", triggers: ["boot"], enabled: true },
    { id: "userAgent|org.example.sync", name: "Sync", location: "userAgent", triggers: ["daily"], enabled: true },
    { id: "loginItem|Editor", name: "Editor", location: "loginItem", triggers: ["logon"], enabled: false },
  ];
  const connections = [
    { protocol: "tcp", ipv6: false, localAddress: "127.0.0.1", localPort: 8080, state: "listen", pid: 20 },
    { protocol: "tcp", ipv6: true, localAddress: "::1", localPort: 443, remoteAddress: "2001:db8::1", remotePort: 50000, state: "established", pid: 21 },
  ];
  const titles = async query => (await inspect({ query })).processTree.titles;
  await inspect({ page: "services", data: { services }, pointerOutside: true });
  assert.deepEqual(await titles("account:root state:running"), ["Backup"]);
  assert.deepEqual(await titles("state:stopped start:manual"), ["Sync"]);
  await toggleFirst("services");
  await inspect({ page: "startup", data: { startup } });
  assert.deepEqual(await titles("location:daemon trigger:boot"), ["Backup"]);
  assert.deepEqual(await titles("location:agent trigger:daily"), ["Sync"]);
  assert.deepEqual(await titles("location:loginItem enabled:false"), ["Editor"]);
  await toggleFirst("startup");
  await inspect({ sort: "enabled", pointerOutside: true });
  await audit("startup-sort");
  const order = (await inspect({ passive: true })).processTree.titles;
  assert.deepEqual(order, ["Backup", "Sync", "Editor"]);
  await inspect({ pointer: { event: "hover", at: "row:0" } });
  const changed = startup.map((row, index) => index === 0 ? { ...row, enabled: false } : row);
  const held = (await inspect({ data: { startup: changed } })).processTree;
  assert.ok(held.heldOrder);
  assert.deepEqual(held.titles, order);
  await inspect({ pointerOutside: true });
  const released = (await inspect({ passive: true })).processTree;
  assert.ok(!released.heldOrder);
  assert.equal(released.titles[0], "Sync");
  await inspect({ page: "network", connectionView: "list", data: { connections } });
  assert.deepEqual((await inspect({ query: "proto:tcp6 rport:50000" })).visibility.pids, [21]);
  assert.deepEqual((await inspect({ query: "state:listen lport:8080" })).visibility.pids, [20]);
  await toggleFirst("network");
  await inspect({
    page: "processes", query: "", pointerOutside: true,
    data: { services: original.services, startup: original.startup, connections: original.connections },
  });
}

async function checkRules() {
  // Work in the hidden secondary window. The fixture records each write
  // instead of applying it, so no process on the Mac receives a rule.
  const ask = control => inspect({ in: "rules", ...control });
  const click = name => ask({ clickAnchor: "rules-" + name });
  const data = rules => ({ settings: { onboarding: 1, rules } });
  await inspect({ dismiss: true, pointerOutside: true, language: "en-US", fontSize: 13, theme: "light" });
  await inspect({ page: "settings", settingsSection: "rules", formValues: { settingsSearch: "" }, data: data([]) });
  await audit("rules-settings");
  const opened = await inspect({ clickAnchor: "rules-manage" });
  assert.ok(opened.rules.open && opened.rules.adding);
  await audit("rules-programs", 1);
  await ask({ formValues: { ruleProgram: "/Applications/Editor.app/Contents/MacOS/Editor" } });
  await audit("rules-typed", 1);
  await click("program");
  const made = await ask({ keys: ["enter"] });
  assert.equal(made.skippedRequest.command, "set_rules");
  assert.equal(made.skippedRequest.args.rules[0].name, "Editor");
  assert.equal(made.skippedRequest.args.rules[0].priority, null);
  assert.equal(made.skippedRequest.args.rules[0].efficiency, null);
  const rules = [
    { id: "editor", name: "Editor", enabled: true, priority: "normal" },
    { id: "runtime", name: "node", enabled: true, efficiency: true },
  ];
  await inspect({ data: data(rules) });
  await audit("rules-edit", 1);
  assert.equal((await click("priority-idle")).skippedRequest.args.rules[0].priority, "idle");
  assert.equal((await click("efficiency-on")).skippedRequest.args.rules[0].efficiency, true);
  assert.equal((await click("row-runtime")).rules.shown, "node");
  await audit("rules-shared", 1);
  const removed = await click("delete");
  assert.equal(removed.rules.removed, "node");
  assert.equal(removed.skippedRequest.args.rules.length, 1);
  await inspect({ data: data(rules.slice(0, 1)) });
  await audit("rules-deleted", 1);
  const restored = await click("undo");
  assert.equal(restored.rules.removed, null);
  assert.equal(restored.skippedRequest.args.rules[1].name, "node");
  const more = Array.from({ length: 8 }, (_, i) => ({ id: "demo" + i, name: "Example" + i, enabled: true }));
  await inspect({ data: data(rules.concat(more)) });
  await audit("rules-many", 1);
  await ask({ formValues: { ruleFilter: "example5" } });
  await audit("rules-filtered", 1);
  assert.equal((await click("row-demo5")).rules.shown, "Example5");
  await click("add");
  assert.equal((await ask({ keys: ["escape"] })).rules.adding, false);
  await audit("rules-escape", 1);
  // The focused text field just disappeared. The next shortcut should
  // still open Add Program in this window, not Run Task on the main one.
  const fresh = await ask({ keys: ["cmd-n"] });
  assert.ok(fresh.rules.adding && !fresh.dialog);
  assert.equal((await ask({ keys: ["cmd-w"] })).rules.open, false);
  const reopened = await inspect({ page: "processes", dialog: "ruleScope", args: { name: "Editor" } });
  assert.ok(reopened.rules.open && reopened.rules.shown === "Editor");
  await audit("rules-reopen", 1);
  assert.equal((await ask({ keys: ["cmd-w"] })).rules.open, false);
  const shared = await inspect({ dialog: "ruleScope", args: { name: "python3" } });
  assert.ok(!shared.rules.open && shared.dialog?.kind === "confirm");
  await inspect({ dismiss: true });
  assert.equal((await inspect({ keys: ["cmd-n"] })).dialog?.kind, "task");
  await inspect({ dismiss: true });
}

async function checkMouseExit() {
  await inspect({
    view: "list", query: "", details: "closed", pointerOutside: true,
    preference: { processSort: { key: "cpu", desc: true }, holdOrderOnHover: true },
  });
  await audit("list-before-hover");
  await inspect({ pointer: { at: "row:0", event: "hover" } });
  const held = await inspect({ sample: { set: { "/processes/3/cpu": 10 } } });
  assert.equal(held.processTree.heldOrder, true);
  assert.equal(held.processTree.titles[0], "Contoso");

  // AppKit reports an exit without a preceding move outside the window.
  const released = await inspect({ mouse: { type: "exit", x: -12, y: 250 }, passive: true });
  assert.equal(released.processTree.heldOrder, false);
  assert.equal(released.processTree.titles[0], "Finder");
  await audit("list-after-exit");
  const repainted = await inspect({ sample: { set: { "/processes/3/cpu": 3 } } });
  assert.equal(repainted.processTree.heldOrder, false);
  assert.equal(repainted.processTree.titles[0], "Contoso");
}

async function checkSignatures() {
  const load = file => JSON.parse(readFileSync(resolve(root, "locales/en-US", file), "utf8"));
  const { signature } = load("details.json");
  const { column, marks } = load("processes.json");
  const signer = "Example Inc.";
  const cases = [
    ["embedded", signature.verified],
    ["adHoc", signature.adHoc],
    ["unsigned", marks.unsigned],
    ["modified", signature.modified],
    ["unconfirmed", signature.unconfirmed],
  ];
  await inspect({ page: "processes", view: "list", details: "open", language: "en-US", query: "" });
  for (const [index, [state, expected]] of cases.entries()) {
    // Provide a signer even for invalid signatures. Only a verified one may be displayed.
    const row = {
      name: "Example" + index, path: "/Applications/Example.app/Contents/MacOS/Example",
      pid: 130 + index, createTime: 500 + index, architecture: "x64", elevated: true, signature: { state, signer },
    };
    await inspect({ sample: { set: { "/processes": [row], "/system/processCount": 1 } } });
    await inspect({ selectRow: 0 });
    const { lastCopy } = await inspect({ keys: ["cmd-shift-c"] });
    assert.ok(lastCopy.includes(column.signature.label) && lastCopy.includes(expected), state);
    assert.equal(lastCopy.includes(signer), state === "embedded", state);
  }
}

async function checkTreemapTargets(original) {
  // Use impossible PIDs in addition to the fixture's process-action guard.
  const processes = [
    { name: "Editor", cpu: 30, appId: "editor", listedApp: true },
    { name: "Editor Helper", cpu: 4, appId: "editor" },
    { name: "Worker", cpu: 3 },
    { name: "Tiny", cpu: 0.01 },
    { name: "IdleApp", cpu: 0, privateWs: 1024 ** 3 },
  ].map((process, index) => ({ pid: 3000000100 + index, createTime: 100 + index, ...process }));
  const replace = rows => inspect({ sample: { set: { "/processes": rows, "/system/processCount": rows.length } } });
  await inspect({
    view: "treemap", treemapMode: "cpu", query: "", details: "auto", pointerOutside: true,
    preference: { processSort: { key: "cpu", desc: true }, confirmEndProcess: true },
  });
  await replace(processes);
  await audit("treemap-targets");
  // End and the arrows skip the idle process and the one grouped in Other.
  assert.equal((await inspect({ keys: ["end"] })).selectedRow, "Worker");
  assert.equal((await inspect({ keys: ["shift-down"] })).selectedRow, "Worker");
  assert.equal((await inspect({ keys: ["cmd-backspace"] })).dialog.kind, "end");
  await inspect({ keys: ["escape"] });
  const vanished = await inspect({ sample: { set: { "/processes/2/cpu": 0 } } });
  assert.equal(vanished.selectedRow, null);
  assert.equal(vanished.details.shown, false);
  assert.equal((await inspect({ keys: ["cmd-backspace"] })).dialog, null);
  // A row visible on either panel is selectable until that panel is removed.
  await inspect({ treemapMode: "sideBySide" });
  assert.equal((await inspect({ keys: ["end"] })).selectedRow, "IdleApp");
  assert.equal((await inspect({ treemapMode: "cpu" })).selectedRow, null);
  await inspect({ query: "helper" });
  assert.equal((await inspect({ keys: ["end"] })).selectedRow, "Editor");
  await inspect({ query: "tiny" });
  assert.equal((await inspect({ keys: ["home", "down"] })).selectedRow, null);
  assert.equal((await inspect({ selectRow: 0 })).selectedRow, null);
  assert.equal((await inspect({ keys: ["cmd-backspace"] })).dialog, null);
  const revealed = await inspect({ preference: { revealProcess: { pid: processes[3].pid } } });
  assert.equal(revealed.processTree.view, "list");
  assert.equal(revealed.selectedRow, "Tiny");
  await inspect({ query: "", view: "list", details: "closed" });
  await replace(original);
}

async function checkLayouts() {
  const locales = resolve(root, "locales");
  const languages = readdirSync(locales).filter(tag => /^[a-z]{2}-[A-Z]{2}$/.test(tag));
  assert.ok(languages.includes("zh-CN") && languages.includes("en-US"));
  for (const language of languages) {
    const expected = JSON.parse(readFileSync(resolve(locales, language, "processes.json"), "utf8")).featured.title;
    for (const [fontSize, theme] of [[13, "light"], [20, "dark"]]) {
      const label = language + "-" + fontSize;
      await inspect({ page: "processes", view: "list", language, theme, fontSize, pointerOutside: true, query: "" });
      assert.equal((await inspect({ dialog: "onboarding" })).dialog.kind, "onboarding", label);
      await audit(label + "-welcome");
      await inspect({ dismiss: true });
      assert.equal((await inspect({ dialog: "featured" })).dialog.title, expected, label);
      await audit(label + "-featured");
      const { dialog, height } = await inspect({ passive: true });
      assert.ok(dialog.height > 0 && dialog.top >= 0 && dialog.top + dialog.height <= height + 1, label);
      await inspect({ dismiss: true });
      await inspect({ view: "treemap", treemapMode: "sideBySide" });
      await audit(label + "-treemap");
      await inspect({ page: "about" });
      await audit(label + "-about");
      await inspect({ dialog: "closeQuit", args: { desktop: true } });
      await audit(label + "-close-quit");
      await inspect({ dismiss: true });
      await inspect({ page: "settings", settingsSection: "language" });
      await audit(label + "-settings");
      await inspect({ formValues: { settingsSearch: "Rosetta" } });
      await audit(label + "-name-marks");
      const search = (await inspect({ passive: true })).sections.search.settings;
      assert.deepEqual(search.sections, ["language"], label);
      assert.equal(search.cards, 1, label);
    }
  }
}

async function checkMenuBar() {
  // An imported Windows configuration can hide its tray icon. On a Mac
  // the menu bar item still exists and its style must remain selectable.
  await inspect({ page: "components", componentsSection: "tray", pointerOutside: true });
  await inspect({ data: { settings: { trayVisible: false, menuBarStyle: "text" }, skippedRequest: null } });
  await audit("menu-bar-import");
  const imported = await inspect({ passive: true });
  assert.ok(!imported.sections.folded.components.includes("trayDisplay"));
  const mixed = await inspect({ clickAnchor: "seg:setting-trayStyle:2" });
  assert.equal(mixed.skippedRequest?.command, "set_tray");
  assert.equal(mixed.skippedRequest.args.menuBarStyle, "mixed");
}

async function checkDesktopMonitor() {
  // Keep all three AppKit windows hidden. Give the monitor two drawing
  // passes for its layout to settle before checking the point dimensions.
  const step = control => inspect({ pointerOutside: true, ...control });
  await step({ dismiss: true, language: "en-US", fontSize: 13, page: "components", motion: "off", uiMotion: "off" });
  const metrics = ["cpu", "cpuTemperature", "cpuClock", "memory", "memoryUsed", "gpu", "disk", "network", "npu"];
  await step({ desktopMonitor: { enabled: true, style: "tiles", graph: "bar", metrics } });
  const opened = await step({ desktopMonitorMenu: "settings" });
  assert.ok(opened.editor.open && opened.editor.tab === "content");
  await audit("monitor-content", 2);
  const before = await step({ passive: true });
  assert.equal(before.monitors.desktop.visible, false);
  assert.equal(before.monitors.desktop.spots, 6);
  const click = clickAnchor => step({ in: "editor", clickAnchor });
  assert.equal((await click("device-gpu")).editor.device, "gpu");
  await step({ in: "editor", keys: ["escape"] });
  assert.equal((await click("editor-tab-look")).editor.tab, "look");
  await audit("monitor-look", 2);
  assert.deepEqual((await step({ passive: true })).editor.stage, before.editor.stage);
  assert.equal((await click("editor-tab-place")).editor.tab, "place");
  await audit("monitor-window", 2);
  await click("editor-desktopCard");
  await step({ desktopMonitor: { zoom: 130, tilesWidth: 336, background: 50, graph: "none", retitle: { cpu: "Contoso" } } });
  await audit("monitor-zoom", 2);
  const tiles = (await step({ passive: true })).monitors.desktop;
  assert.equal(tiles.card, false);
  assert.equal(tiles.blocks[0].title, "Contoso");
  assert.equal(tiles.points[0], Math.round(tiles.size[0] * 1.3));
  await step({ desktopMonitorMenu: "look:matrix" });
  await audit("monitor-matrix", 2);
  await step({ desktopMonitorStretch: { edge: "left", width: 4000, done: true } });
  await audit("monitor-double", 2);
  const matrix = (await step({ passive: true })).monitors.desktop;
  assert.equal(matrix.style, "matrix");
  assert.equal(matrix.columns, "double");
  assert.equal((await step({ desktopMonitor: { enabled: false } })).monitors.desktop, null);
  assert.equal((await step({ in: "editor", keys: ["cmd-w"] })).editor.open, false);
}

try {
  await checkHistory();
  const processes = ["Contoso", "Contoso Helper", "Worker", "Finder"].map((name, i) => ({
    name, pid: i + 20, createTime: 100 + i, cpu: 6 - i, path: `/Applications/${name}.app/Contents/MacOS/${name}`,
    netReceived: 2048, netSent: 1024, privateWs: (4 - i) * 1024 ** 3,
  }));
  processes[0].appId = "20:100";
  processes[1].appId = "20:100";
  processes[0].listedApp = true;
  processes[2].commandLine = "Worker sync.js --port 4200";
  const list = await inspect({ page: "processes", view: "list", motion: "off", uiMotion: "off", details: "closed" });
  assert.equal(list.history.tableFocused, false);
  await checkSignatures();
  await inspect({ details: "closed" });
  await inspect({ sample: { set: { "/processes": processes, "/system/processCount": processes.length } } });
  const ids = async (query, preference) => (await inspect({ query, preference })).visibility.pids;
  assert.deepEqual(await ids("SYNC.JS"), [22]);
  assert.deepEqual(await ids("4200"), []);
  // Column totals include filtered rows and use the selected rate units.
  const processColumns = { selected: ["name", "net", "netReceived", "netSent"], autoWidth: true, fullWidth: false };
  for (const [netUnit, expected] of [
    ["bytes", ["12 KB/s", "8 KB/s", "4 KB/s"]],
    ["bits", ["98.3 Kbps", "65.5 Kbps", "32.8 Kbps"]],
  ]) {
    await ids("worker", { processColumns, netUnit });
    send({ inspectColumns: netUnit });
    const { totals } = (await waitFor("ui-process-columns", netUnit)).state;
    // macOS selects the decimal separator independently of the UI language.
    const rates = [totals.net, totals.netReceived, totals.netSent].map(value => value.replace(/[,٫]/, "."));
    assert.deepEqual(rates, expected);
  }
  await inspect({ preference: { netUnit: "bytes", processColumns: null } });
  assert.deepEqual(await ids("worker|finder"), [22, 23]);
  assert.deepEqual(await ids(" | | "), [20, 21, 22, 23]);
  assert.deepEqual(await ids("", { "processes.featured": ["contoso"], "processes.featuredOnly": true }), [20, 21]);
  assert.deepEqual(await ids("helper|finder"), [21]);
  assert.deepEqual(await ids("finder", { "processes.featuredOnly": false }), [23]);
  await inspect({ query: "", view: "apps", pointerOutside: true });
  await audit("process-list");
  const picked = await inspect({ keys: ["cmd-a"] });
  assert.equal(picked.pickedRows.length, 3);
  await inspect({ view: "treemap", treemapMode: "sideBySide" });
  await audit("treemap-side");
  const distribution = await inspect({ passive: true });
  assert.deepEqual(distribution.pickedRows, []);
  assert.equal(distribution.selectedRow, picked.selectedRow);
  assert.deepEqual((await inspect({ keys: ["cmd-a", "shift-down"] })).pickedRows, []);
  const { panel, blocks } = distribution.treemap;
  assert.ok(panel[0] > 0 && panel[1] > 0);
  assert.equal(blocks.cpu[0].title, "Contoso");
  assert.equal(blocks.cpu[0].members, 2);
  assert.equal(blocks.cpu[0].value, "11%");
  assert.equal(blocks.memory[0].title, "Contoso");
  assert.equal(blocks.memory[0].members, 2);
  await inspect({ hoverAnchor: "treemap-tile:cpu:0" });
  await audit("treemap-hover");
  assert.equal((await inspect({ passive: true })).treemap.card, "Contoso");
  assert.equal((await inspect({ clickAnchor: "treemap-tile:cpu:0" })).selectedRow, "Contoso");
  await inspect({ treemapMode: "stacked", query: "sync.js" });
  await audit("treemap-stacked");
  const stacked = await inspect({ passive: true });
  assert.ok(stacked.treemap.panel[0] > panel[0] && stacked.treemap.panel[1] < panel[1]);
  assert.equal(stacked.treemap.blocks.cpu[0].title, "Worker");
  assert.equal((await inspect({ treemapMode: "cpu" })).treemap.blocks.memory, undefined);
  assert.equal((await inspect({ treemapMode: "memory" })).treemap.blocks.cpu, undefined);
  await inspect({ view: "list", query: "finder" });
  const selected = await inspect({ selectRow: 0 });
  assert.ok(selected.selectedRow);
  assert.deepEqual(selected.details, { mode: "closed", shown: false });
  const peek = await inspect({ preference: { openDetails: null } });
  assert.deepEqual(peek.details, { mode: "closed", shown: true });
  assert.equal((await inspect({ dialog: "featured" })).dialog.kind, "featured");
  await inspect({ dismiss: true });
  // Fixture mode suppresses all process actions. Use an impossible PID and a
  // fake birth time as well, including when testing immediate confirmation.
  const target = { name: "Contoso", members: [{ pid: 3000000000, createTime: 1 }] };
  assert.equal((await inspect({ dialog: "end", args: target })).dialog.kind, "end");
  await inspect({ dismiss: true });
  assert.equal((await inspect({ preference: { confirmEndProcess: false }, dialog: "endTree", args: target })).dialog, null);
  assert.equal((await inspect({ preference: { confirmEndProcess: true }, dialog: "endTree", args: target })).dialog.kind, "endTree");
  await inspect({ dismiss: true });
  const memory = await inspect({ page: "performance", deviceKind: "memory", preference: { memoryPage: "details" } });
  assert.equal(memory.performance.memoryPage, "details");
  assert.ok(memory.performance.named.includes("cpu"));
  const cpuName = async (hidden) => (await inspect({ preference: { perfDeviceNameHidden: { key: "cpu", hidden } } })).performance;
  assert.ok(!(await cpuName(true)).named.includes("cpu"));
  assert.ok((await cpuName(false)).named.includes("cpu"));
  const gpu = await inspect({ deviceKind: "gpu", preference: { gpuPage: "details", memoryPage: "overview" } });
  assert.equal(gpu.performance.gpuPage, "details");
  assert.equal(gpu.performance.memoryPage, "overview");
  for (const page of ["performance", "history", "services", "startup", "network", "components", "settings", "about", "processes"]) {
    assert.equal((await inspect({ page })).page, page);
  }
  await checkTreemapTargets(processes);
  await checkMouseExit();
  await checkProcessFeatures(processes);
  await checkListSearch();
  // The fixture records the picker request instead of opening a system sheet.
  const settings = JSON.parse(readFileSync(resolve(root, "locales/en-US/settings.json"), "utf8"));
  await inspect({ page: "settings", settingsSection: "data", pointerOutside: true });
  await audit("history-settings");
  await inspect({ formValues: { settingsSearch: settings.data.history.place.title } });
  await audit("history-place");
  const pickedFolder = await inspect({ clickAnchor: "history-change-dir" });
  assert.equal(pickedFolder.skippedRequest?.command, "pick_path");
  assert.deepEqual(pickedFolder.skippedRequest.args, { folder: true, history: true });
  await inspect({ formValues: { settingsSearch: "" } });
  // The fixture replaces the updater so a manual check never goes online.
  // Draw the hidden page to place the hit targets before clicking the button.
  await inspect({ page: "about", language: "en-US", data: { updates: { state: "idle" } } });
  await audit("about-update-check");
  assert.equal((await inspect({ clickAnchor: "about-check-update" })).skippedRequest?.command, "check_update");
  const status = settings.update.status;
  const checked = await inspect({ data: { updates: { state: "upToDate", checksEnded: 1 } } });
  assert.ok(checked.toasts.includes(status.upToDate), JSON.stringify(checked.toasts));
  await inspect({ data: { updates: { state: "ready", version: "9.9.9", checksEnded: 1 } } });
  await audit("about-update-ready");
  assert.equal((await inspect({ clickAnchor: "about-check-update" })).dialog?.kind, "update");
  await inspect({ dismiss: true, pointerOutside: true });
  // Exercise the desktop-monitor prompt without actually exiting or saving.
  const closeQuit = { dialog: "closeQuit", args: { desktop: true } };
  assert.equal((await inspect(closeQuit)).dialog?.kind, "closeQuit");
  await audit("close-quit-keep");
  const keep = await inspect({ keys: ["enter"] });
  assert.equal(keep.dialog, null);
  assert.equal(keep.skippedRequest?.command, "set_close_to_tray");
  assert.equal(keep.skippedRequest?.args.enabled, true);
  await inspect(closeQuit);
  await audit("close-quit-exit");
  assert.equal((await inspect({ clickAnchor: "close-quit-exit" })).skippedRequest?.command, "quit");
  await checkOverview();
  if (args.includes("--layout")) await checkLayouts();
  await checkRules();
  await checkDesktopMonitor();
  await checkMenuBar();
  await checkLanguagePlugin();
  send({ exit: true });
  const limit = setTimeout(() => child.kill(), 15000);
  try {
    assert.deepEqual(await exit, [0, null]);
  } finally {
    clearTimeout(limit);
  }
  console.log(t(`Mac 隐藏窗口检查通过，共 ${checks} 步`, `Mac hidden-window checks passed (${checks} steps)`));
} finally {
  if (child.exitCode === null && child.signalCode === null) child.kill();
  await exit;
  rmSync(data, { recursive: true, force: true });
}
