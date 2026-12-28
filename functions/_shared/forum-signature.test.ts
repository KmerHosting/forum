import { type ForumCall, ForumCallError, forumSignature, verifyForumCall } from "./forum-signature.ts";

const SECRET = "a-secret-of-at-least-thirty-two-characters";
const NOW = 1_800_000_000_000;
const ID = "11111111-1111-4111-8111-111111111111";
const PATH = "/forum-media/22222222-2222-4222-8222-222222222222/640.webp";
const encoder = new TextEncoder();

function equal(actual: unknown, expected: unknown, what = "") {
  if (actual !== expected) throw new Error(`${what} expected ${expected}, got ${actual}`);
}
function store(fail = false) {
  const seen = new Set<string>();
  return {
    rpc: (_: string, args: Record<string, unknown>) => {
      const id = String(args.p_request_id);
      const fresh = !seen.has(id);
      seen.add(id);
      return Promise.resolve(fail ? { data: null, error: { message: "down" } } : { data: fresh, error: null });
    },
    seen,
  };
}
const call: ForumCall = { method: "PUT", path: PATH, contentType: "image/webp", body: encoder.encode("image") };

async function request(change: Partial<{ timestamp: string; id: string; signature: string; path: string; body: string; type: string; method: string }> = {}) {
  const timestamp = change.timestamp ?? String(NOW / 1000);
  const id = change.id ?? ID;
  return new Request(`https://x.supabase.co/functions/v1${change.path ?? PATH}`, {
    method: change.method ?? "PUT",
    headers: {
      "content-type": change.type ?? "image/webp",
      "x-forum-timestamp": timestamp,
      "x-forum-request-id": id,
      "x-forum-signature": change.signature ?? await forumSignature(SECRET, timestamp, id, call),
    },
    body: change.body ?? "image",
  });
}
async function status(run: Promise<unknown>) {
  try {
    await run;
    return 200;
  } catch (error) {
    if (error instanceof ForumCallError) return error.status;
    throw error;
  }
}
const verify = (db: unknown, input: Request, max = 1_000, secret = SECRET) => status(verifyForumCall(db, input, max, { secret, now: NOW }));

Deno.test("both halves sign alike", async () => {
  // The same value is in server/src/safety/signed.rs.
  equal(await forumSignature(SECRET, "1800000000", ID, call), "5d213919e321ea5dbb9436b725e2ea1734fb0827353e77a34f6a96b26e6ee08e");
});

Deno.test("a signed call passes once", async () => {
  const db = store();
  equal(await verify(db, await request()), 200);
  equal(await verify(db, await request()), 401, "again");
  equal(await verify(store(true), await request()), 503, "store down");
});

Deno.test("refuses every change, and unsigned traffic writes nothing", async () => {
  const db = store();
  const old = String(NOW / 1000 - 121);
  for (const change of [{ body: "other" }, { path: PATH.replace("640", "320") }, { type: "image/png" }, { method: "POST" }, { signature: "0".repeat(64) }, { signature: "" }, { id: "x" }, { timestamp: "soon" }, { timestamp: old }, { timestamp: String(NOW / 1000 + 121) }]) {
    equal(await verify(db, await request(change)), 401, JSON.stringify(change));
  }
  equal(await verify(db, await request(), 3), 413, "too large");
  equal(await verify(db, await request(), 1_000, "short"), 503, "no secret");
  equal(db.seen.size, 0, "claimed");
});
