import { canModerate, currentUser } from "@/lib/auth";
import { listUsers } from "@/lib/db";

export const dynamic = "force-dynamic";
export async function GET() { const user = await currentUser(); if (!canModerate(user)) return Response.json({ error: "Accès refusé." }, { status: 403 }); return Response.json({ users: listUsers() }); }
