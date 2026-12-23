// ANSI foregrounds target at least 4.5:1 against the theme background.
// Keep explicit ANSI black and white visible on both surfaces.
export function terminalTheme(dark: boolean) {
  const foreground = dark ? '#e6e5e1' : '#252523'
  const background = dark ? '#191918' : '#fafaf8'
  return {
    foreground, background, cursor: foreground, cursorAccent: background,
    selectionBackground: dark ? '#ffffff30' : '#00000022',
    ...(dark ? {
      black: '#949492', red: '#ff8880', green: '#81cc99', yellow: '#e1b963',
      blue: '#87baff', magenta: '#d7a2db', cyan: '#74cccc', white: '#d6d5d2',
      brightBlack: '#aaa9a6', brightRed: '#ffa79f', brightGreen: '#a1eba8',
      brightYellow: '#f6d582', brightBlue: '#a4cdff', brightMagenta: '#efbeeb',
      brightCyan: '#9fe4e4', brightWhite: '#ffffff',
    } : {
      black: '#191918', red: '#a42325', green: '#176335', yellow: '#785100',
      blue: '#174e9c', magenta: '#813479', cyan: '#006061', white: '#61615e',
      brightBlack: '#696966', brightRed: '#c12b32', brightGreen: '#06753e',
      brightYellow: '#896000', brightBlue: '#185fc2', brightMagenta: '#9e418c',
      brightCyan: '#006f74', brightWhite: '#70706c',
    }),
  }
}
