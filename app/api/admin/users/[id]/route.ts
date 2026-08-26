import { currentUser } from "@/lib/auth";
import { moderateUser, type Role } from "@/lib/db";

export async function PATCH(request: Request, context: { params: Promise<{ id: string }> }) { const user = await currentUser(); if (!user || user.role !== "admin") return Response.json({ error: "Accès refusé." }, { status: 403 }); try { moderateUser(Number((await context.params).id), await request.json() as { role?: Role; status?: "active" | "suspended" }); return Response.json({ ok: true }); } catch (error) { return Response.json({ error: error instanceof Error ? error.message : "Mise à jour impossible." }, { status: 400 }); } }
