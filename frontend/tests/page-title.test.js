import assert from "node:assert/strict";
import { globSync } from "node:fs";
import { dirname, sep } from "node:path";
import { describe, it } from "node:test";
import { APP_TITLE, ROUTE_PAGE_TITLES, resolvePageTitle } from "../src/lib/page-title.ts";

describe("route page title registry", () => {
  it("registers a non-empty title for every +page.svelte route", () => {
    const discoveredRoutes = globSync("**/+page.svelte", {
      cwd: new URL("../src/routes/", import.meta.url),
    })
      .map((file) => {
        const directory = dirname(file);
        return directory === "." ? "/" : `/${directory.split(sep).join("/")}`;
      })
      .sort();
    assert.ok(discoveredRoutes.length > 0, "expected at least one +page.svelte route");

    for (const [routeId, title] of Object.entries(ROUTE_PAGE_TITLES)) {
      assert.ok(
        typeof title === "string" && title.trim().length > 0,
        `missing non-empty title in ROUTE_PAGE_TITLES for route "${routeId}"`,
      );
    }

    const registeredRoutes = Object.keys(ROUTE_PAGE_TITLES).sort();
    assert.deepEqual(
      registeredRoutes,
      discoveredRoutes,
      "ROUTE_PAGE_TITLES keys should match all discovered +page.svelte routes",
    );
  });

  it("prefers non-empty pageTitle overrides and falls back to registry then APP_TITLE", () => {
    assert.equal(resolvePageTitle("/runs/[id]", "Run #123"), "Run #123 | garimpo");
    assert.equal(resolvePageTitle("/runs/[id]", "   "), "Run Details | garimpo");
    assert.equal(resolvePageTitle("/runs/[id]"), "Run Details | garimpo");
    assert.equal(resolvePageTitle("/schedule"), "Schedule | garimpo");
    assert.equal(resolvePageTitle("/inbox/checks"), "Checks | garimpo");
    assert.equal(resolvePageTitle("/login"), "Sign in | garimpo");
    assert.equal(resolvePageTitle("/logout"), "Sign Out | garimpo");
    assert.equal(resolvePageTitle("/unknown-route"), APP_TITLE);
    assert.equal(resolvePageTitle(null), APP_TITLE);
    assert.equal(resolvePageTitle(undefined), APP_TITLE);
    assert.equal(resolvePageTitle(null, "  Custom  "), "Custom | garimpo");
    assert.equal(resolvePageTitle("toString"), APP_TITLE);
  });
});
