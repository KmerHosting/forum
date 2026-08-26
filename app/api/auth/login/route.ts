import { setSession } from "@/lib/auth";
import { authenticate } from "@/lib/db";

export async function POST(request: Request) {
  try { const input = await request.json(); const user = authenticate(input.email, input.password); if (!user) return Response.json({ error: "Email ou mot de passe incorrect." }, { status: 401 }); await setSession(user.id); return Response.json({ user }); }
  catch (error) { return Response.json({ error: error instanceof Error ? error.message : "Connexion impossible." }, { status: 400 }); }
}
