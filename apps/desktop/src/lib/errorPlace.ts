/**
 * Where an error happened in Hoplet's own bundle, such as `TypeError:index-4f2a.js:12:345`. The
 * message is left out because it can quote what is on screen.
 */
export function errorPlace(error: unknown): string {
  if (!(error instanceof Error)) return 'Error:unknown:0'
  const name = /^[A-Za-z]{1,40}$/.test(error.name) ? error.name : 'Error'
  // Some engines start the stack with the message.
  const frames = (error.stack ?? '').replace(error.message, '')
  const at = /([\w.-]+\.(?:js|tsx?|jsx))(?:\?[^:\s)]*)?:(\d+)(?::(\d+))?/.exec(frames)
  return at ? `${name}:${at[1]}:${at[2]}:${at[3] ?? 0}` : `${name}:unknown:0`
}
