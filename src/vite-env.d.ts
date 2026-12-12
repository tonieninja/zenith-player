/// <reference types="vite/client" />

declare module 'virtual:library-licenses' {
  const texts: string[];
  export default texts;
}

interface Window {
  __zenithCacheCleanup?: () => unknown;
}
