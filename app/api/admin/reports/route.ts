import { canModerate, currentUser } from "@/lib/auth";
import { listReports, resolveReport } from "@/lib/db";

export const dynamic = "force-dynamic";
export async function GET() { const user = await currentUser(); if (!canModerate(user)) return Response.json({ error: "Accès refusé." }, { status: 403 }); return Response.json({ reports: listReports() }); }
export async function PATCH(request: Request) { const user = await currentUser(); if (!canModerate(user)) return Response.json({ error: "Accès refusé." }, { status: 403 }); const input = await request.json(); if (!['resolved', 'dismissed'].includes(input.status)) return Response.json({ error: "Statut invalide." }, { status: 400 }); resolveReport(Number(input.id), input.status); return Response.json({ ok: true }); }
