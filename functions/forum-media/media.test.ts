import { ForumCallError } from "../_shared/forum-signature.ts";
import { type Bucket, media } from "./media.ts";

const DIRECTORY = "/forum-media/22222222-2222-4222-8222-222222222222";
const WEBP = new TextEncoder().encode("RIFF0000WEBPVP8 ");

function equal(actual: unknown, expected: unknown, what = "") {
  if (actual !== expected) throw new Error(`${what} expected ${expected}, got ${actual}`);
}
function bucket() {
  const log: string[] = [];
  const fake: Bucket = {
    upload: (path, _, options) => {
      log.push(`put ${path} ${options.contentType} ${options.cacheControl}`);
      return Promise.resolve({ error: null });
    },
    remove: (paths) => {
      log.push(`delete ${paths.join()}`);
      return Promise.resolve({ error: null });
    },
  };
  return { fake, log };
}
async function run(method: string, path: string, contentType = "image/webp", body = WEBP) {
  const { fake, log } = bucket();
  try {
    await media({ method, path, contentType, body }, fake);
    return log.join();
  } catch (error) {
    if (error instanceof ForumCallError) return error.status;
    throw error;
  }
}

Deno.test("writes and removes one image", async () => {
  equal(await run("PUT", `${DIRECTORY}/640.webp`), "put 22222222-2222-4222-8222-222222222222/640.webp image/webp 31536000");
  equal(await run("DELETE", `${DIRECTORY}/640.webp`), "delete 22222222-2222-4222-8222-222222222222/640.webp");
});

Deno.test("refuses other places, other files and other methods", async () => {
  for (const path of ["/forum-media/640.webp", "/forum-media/a/640.webp", `${DIRECTORY}/a/b.webp`, `${DIRECTORY}/../x.webp`, `${DIRECTORY}/x.svg`, `${DIRECTORY}/X.webp`, `${DIRECTORY}/.webp`, `${DIRECTORY}/%2e.webp`, `/other${DIRECTORY}/640.webp`, `${DIRECTORY}/640.webp/`]) {
    equal(await run("PUT", path), 404, path);
    equal(await run("DELETE", path), 404, path);
  }
  equal(await run("PUT", `${DIRECTORY}/640.webp`, "text/html"), 415);
  equal(await run("PUT", `${DIRECTORY}/640.png`, "image/png"), 415, "a webp called png");
  equal(await run("PUT", `${DIRECTORY}/640.webp`, "image/webp", new TextEncoder().encode("<html>")), 415);
  equal(await run("POST", `${DIRECTORY}/640.webp`), 405);
});
