// The flow view's build-time modules (flowBuild.mts): the design tokens as a style sheet, and one language's words.
declare module 'virtual:desk-tokens.css'
declare module 'virtual:flow-labels/*' {
  const words: Readonly<Record<string, string>>
  export default words
}
declare module 'virtual:desk-labels/*' {
  const words: Readonly<Record<string, string>>
  export default words
}
// The page's words of one language (vite.config.mts).
declare module 'virtual:app-labels/*' {
  const words: Readonly<Record<string, string>>
  export default words
}
