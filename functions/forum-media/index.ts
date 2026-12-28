// PUT and DELETE /forum-media/<uuid>/<name>.<webp|jpg|png>, signed by the server of
// forum.kmerhosting.com (see _shared/forum-signature.ts and media.ts). Answers 204.
import "jsr:@supabase/functions-js/edge-runtime.d.ts";
import { createClient } from "npm:@supabase/supabase-js@2.95.3";
import { ForumCallError, verifyForumCall } from "../_shared/forum-signature.ts";
import { MAX_BYTES, media } from "./media.ts";

const db = createClient(Deno.env.get("SUPABASE_URL")!, Deno.env.get("SUPABASE_SERVICE_ROLE_KEY")!, { auth: { persistSession: false, autoRefreshToken: false } });
const refuse = (status: number, error: string) => new Response(JSON.stringify({ error }), { status, headers: { "Content-Type": "application/json", "Cache-Control": "no-store" } });

Deno.serve(async (request) => {
  try {
    await media(await verifyForumCall(db, request, MAX_BYTES), db.storage.from("forum-media"));
    return new Response(null, { status: 204 });
  } catch (error) {
    if (error instanceof ForumCallError) return refuse(error.status, error.code);
    console.error("forum-media failed", error);
    return refuse(502, "storage_failed");
  }
});
