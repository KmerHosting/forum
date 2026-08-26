import { canModerate, currentUser } from "@/lib/auth";
import { deleteTopic, moderateTopic } from "@/lib/db";

export async function PATCH(request: Request, context: { params: Promise<{ id: string }> }) { const user = await currentUser(); if (!canModerate(user)) return Response.json({ error: "Accès refusé." }, { status: 403 }); const id = Number((await context.params).id); try { moderateTopic(id, await request.json()); return Response.json({ ok: true }); } catch (error) { return Response.json({ error: error instanceof Error ? error.message : "Mise à jour impossible." }, { status: 400 }); } }
export async function DELETE(_request: Request, context: { params: Promise<{ id: string }> }) { const user = await currentUser(); if (!user || user.role !== "admin") return Response.json({ error: "Seuls les administrateurs peuvent supprimer une discussion." }, { status: 403 }); deleteTopic(Number((await context.params).id)); return Response.json({ ok: true }); }
