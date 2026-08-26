import type { Metadata } from "next";
import "@carbon/styles/css/styles.css";
import "./styles.css";

export const metadata: Metadata = {
  title: "Communauté KmerHosting",
  description: "Forum communautaire KmerHosting",
};

export default function RootLayout({ children }: Readonly<{ children: React.ReactNode }>) {
  return <html lang="fr"><body>{children}</body></html>;
}
