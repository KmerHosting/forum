import { currentUser } from "@/lib/auth";

export const dynamic = "force-dynamic";
export async function GET() { return Response.json({ user: await currentUser() }, { headers: { "cache-control": "no-store" } }); }
