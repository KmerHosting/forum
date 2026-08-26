import { currentUser, setSession } from "@/lib/auth";
import { createUser } from "@/lib/db";

export async function POST(request: Request) {
  try {
    const input = await request.json();
    const id = createUser(input);
    await setSession(id);
    return Response.json({ user: await currentUser() }, { status: 201 });
  } catch (error) { return Response.json({ error: error instanceof Error ? error.message : "Inscription impossible." }, { status: 400 }); }
}
