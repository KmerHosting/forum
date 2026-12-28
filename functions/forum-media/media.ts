// Images of forum.kmerhosting.com, already re-encoded by its server: put in, or removed from, the
// public bucket "forum-media". Only signed calls of that server get here.
import { type ForumCall, ForumCallError } from "../_shared/forum-signature.ts";

export const MAX_BYTES = 5 * 1024 * 1024;

/** One random directory and a plain name: no other object can be reached. */
const PATH_RE = /^\/forum-media\/([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}\/[a-z0-9-]{1,40}\.(webp|jpg|png))$/;
const TYPES: Record<string, string> = { webp: "image/webp", jpg: "image/jpeg", png: "image/png" };

function looksLike(extension: string, bytes: Uint8Array) {
  const text = (start: number, end: number) => String.fromCharCode(...bytes.subarray(start, end));
  if (extension === "webp") return text(0, 4) === "RIFF" && text(8, 12) === "WEBP";
  if (extension === "png") return text(0, 8) === "\x89PNG\r\n\x1a\n";
  return bytes[0] === 0xff && bytes[1] === 0xd8 && bytes[2] === 0xff;
}

export type Bucket = {
  upload: (path: string, body: Uint8Array<ArrayBuffer>, options: { contentType: string; cacheControl: string; upsert: boolean }) => Promise<{ error: unknown }>;
  remove: (paths: string[]) => Promise<{ error: unknown }>;
};

export async function media(call: ForumCall, bucket: Bucket) {
  const match = call.path.match(PATH_RE);
  if (!match) throw new ForumCallError(404, "not_found");
  const [, path, extension] = match;
  if (call.method === "DELETE") {
    const { error } = await bucket.remove([path]);
    if (error) throw error;
    return;
  }
  if (call.method !== "PUT") throw new ForumCallError(405, "method_not_allowed");
  if (call.contentType !== TYPES[extension] || !looksLike(extension, call.body)) throw new ForumCallError(415, "not_an_image");
  // A name is never given to another image, so browsers may keep it for a year. The server tries
  // again after a lost answer: writing the same image twice is fine.
  const { error } = await bucket.upload(path, call.body, { contentType: TYPES[extension], cacheControl: "31536000", upsert: true });
  if (error) throw error;
}
