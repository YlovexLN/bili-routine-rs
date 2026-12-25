# 前端规则与 UI/UX 标准

适用于 `web/` 下所有页面、组件与样式。

## 技术栈与边界

- React 18 + TypeScript（严格模式）+ Vite 6 + Tailwind CSS v4 + shadcn/ui + Lucide React。
- 不引入 Vue / Svelte 等第二套框架，不引入重型 UI 库；新依赖保持轻量。
- 样式使用 Tailwind CSS v4（CSS-first，无 `tailwind.config.js`）。主题令牌定义在
  `web/src/index.css` 的 `@theme inline`；新增颜色必须同时写 `:root`、`.dark` 并映射
  `--color-*`，否则类名不会生成。
- API 统一走 `web/src/api/client.ts`，组件内不直接 `fetch`。
- 不得虚构后端没有的能力：UI 不出现无法真正工作的按钮或数据。
- 路由使用自研 `web/src/components/layout/router.tsx`，不用 react-router。
- 动效仅在确有需要时使用 Motion。

## 设计系统与视觉要求

- 不在业务组件里硬编码颜色，一律使用语义 token（`bg-card`、`text-muted-foreground`、
  `border-border` 等）；所有组件同时适配 Light / Dark。
- 品牌粉只用于主操作、选中态、重要数据、品牌标识。
- 层次靠「背景明度差 + 1px 柔和边框 + 极轻阴影」三层，阴影走 `shadow-2xs/ xs/ sm/ md` 令牌。
- 间距节奏：卡片网格 20px、区块 20px、页面内边距 24–28px。
- 圆角阶梯：控件 10px、卡片 14px、浮层 18px，统一走 `--radius-*`，不写死。
- 字号一律用 **rem**（如 `text-[0.8125rem]` = 13px），不写 `text-[13px]`，尊重用户浏览器字号设置。
- 行高：普通块用 `min-height`；表格行用 `height`（浏览器把 `table-row` 的 `height` 当作最小高度，
  `min-height` 对 `table-row` 不生效），字号放大时不裁切。
- 按钮高 36px、图标 16–20px、动画 150–200ms；主按钮可用品牌色渐变与柔和投影。
- 标题与说明用 `text-pretty`（Tailwind 类，对应 `text-wrap: pretty`）；正文行宽上限约 68 字符。
- 视觉判断按高级 UI/UX 标准：信息层级、对齐、留白、密度、对比度与交互状态完整；不满足时先改设计再交付。

## 响应式与移动端

- 覆盖 `≤640px`：侧边栏抽屉、表格横向滚动或切卡片，弹层不溢出视口。
- 移动端高度使用动态视口单位（`min-h-dvh` / `h-dvh`）并处理安全区；固定高度页面避免出现不必要的页面滚动。
- 触控目标足够大，避免依赖 hover 才能使用的交互；移动端不因自动聚焦等行为遮挡操作区域。

## 组件与代码

- 组件职责单一；业务逻辑与 UI 分离。
- 避免不必要的 `useEffect`，不滥用 Context。
- 严格 TypeScript，不用 `any`（用 `unknown` + 类型守卫）。
- 表单与输入控件保持统一主题（使用项目 `components/ui/` 组件与 Radix 基础组件），
  不得让原生控件的弹层破坏 Light / Dark 配色。
- 交互状态（hover / focus-visible / active / disabled / open / selected）完整且使用语义 token。
- 修改 UI 后运行 `cd web && ./node_modules/.bin/tsc --noEmit`；验证 Light / Dark 与移动端（≤640px）。
