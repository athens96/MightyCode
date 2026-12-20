// Packages the desktop page's code-colour and diff modules import. The web swaps those modules for stand-ins at build time
// (flowBuild.mts) and ships none of these, so the type check reads them as untyped.
declare module '@pierre/diffs'
declare module '@pierre/diffs/*'
declare module '@pierre/theme/*'
declare module '@pierre/theming'
declare module '@shikijs/*'
declare module 'shiki/*'
