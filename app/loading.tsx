'use client';

import { Column, Grid, SkeletonText, Tile } from '@carbon/react';

export default function LoadingPage() {
  return <main id="main-content" className="forum-page" aria-live="polite" aria-busy="true"><Grid><Column sm={4} md={6} lg={10}><SkeletonText width="24%" /><SkeletonText heading width="72%" /><SkeletonText paragraph lineCount={2} width="90%" /></Column><Column sm={4} md={8} lg={16}><Grid narrow>{[0, 1, 2, 3].map((item) => <Column sm={4} md={4} lg={8} key={item}><Tile className="forum-loading-tile"><SkeletonText width="80%" /></Tile></Column>)}</Grid></Column></Grid></main>;
}
