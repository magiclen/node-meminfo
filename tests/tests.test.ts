import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { free, meminfo } from "../src/index.ts";

describe("meminfo", () => {
    it("gets all fields from /proc/meminfo", () => {
        const result = meminfo();

        assert.ok(result.MemTotal > 0);
        assert.equal(result.MemTotal % 1024, 0);

        for (const value of Object.values(result)) {
            assert.ok(Number.isSafeInteger(value));
        }
    });
});

describe("free", () => {
    it("gets memory information in the same format as the free command", () => {
        const { mem, swap } = free();

        const values = [
            mem.total,
            mem.used,
            mem.free,
            mem.shared,
            mem.buffers,
            mem.cache,
            mem.available,
            swap.total,
            swap.used,
            swap.free,
            swap.cache,
        ];

        for (const value of values) {
            assert.ok(Number.isSafeInteger(value));
        }
    });

    it("has the same totals as meminfo", () => {
        const info = meminfo();
        const result = free();

        assert.equal(result.mem.total, info.MemTotal);
        assert.equal(result.swap.total, info.SwapTotal);
    });
});
