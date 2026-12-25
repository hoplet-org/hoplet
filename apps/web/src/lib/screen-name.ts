/** `/_app/apps/$appId/logs` → `apps.app.logs`. Route IDs never hold the values in an address. */
export function screenName(routeId: string): string {
  const parts = routeId
    .split('/')
    .filter((part) => part && !part.startsWith('_'))
    .map((part) => part.replace(/^\$(.*?)(Id)?$/, '$1'))
  return parts.join('.') || 'overview'
}
