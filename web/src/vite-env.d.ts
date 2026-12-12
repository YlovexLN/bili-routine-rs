/// <reference types="vite/client" />

/*
 * 让 `import.meta.env.BASE_URL` 等 Vite 注入的常量在 TypeScript 里有类型。
 * 资源引用统一走 `${import.meta.env.BASE_URL}xxx.png`，这样改 vite.config 的 base 时不用改组件。
 */
