import assert from 'node:assert/strict'
import test from 'node:test'
import { screenName } from '../src/lib/screen-name.ts'

test('screens are named by route, not by address', () => {
  assert.equal(screenName('/_app/'), 'overview')
  assert.equal(screenName('/_app/databases/'), 'databases')
  assert.equal(screenName('/_app/apps/$appId/logs'), 'apps.app.logs')
  assert.equal(screenName('/_app/settings/github/callback'), 'settings.github.callback')
})
