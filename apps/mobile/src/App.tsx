import { WelcomeView } from './views/WelcomeView'
import { toast } from '@hoplet/ui/toast'
import { useCallback, useEffect, useState } from 'react'
import { allowCache, pruneCache, purgeCache } from './lib/cache'
import { errorText, ipc, type Server } from './lib/ipc'
import { useNav } from './lib/useNav'
import { PairView } from './views/PairView'
import { ServerView } from './views/ServerView'
import { ServersView } from './views/ServersView'

export default function App() {
  const { route, push, replace, back } = useNav()
  const [servers, setServers] = useState<Server[] | null>(null)
  const [error, setError] = useState<string | null>(null)

  const reload = useCallback(async () => {
    try {
      const list = await ipc.servers()
      setServers(list)
      setError(null)
      pruneCache(list.map((s) => s.id))
    } catch (cause) {
      setError(errorText(cause))
    }
  }, [])

  useEffect(() => {
    void reload()
  }, [reload])

  async function forget(id: string) {
    await ipc.forget(id)
    purgeCache(id)
    await reload()
  }

  if (!servers && !error)
    return (
      <div className="launch">
        <img src="/hoplet.svg" width="112" alt="Hoplet" />
      </div>
    )
  if (route.name === 'home' && servers?.length === 0 && !error) {
    return <WelcomeView onStart={() => push({ name: 'pair' })} />
  }

  if (route.name === 'pair') {
    return (
      <PairView
        initialUrl={route.url}
        onBack={back}
        replaceId={route.replaceId}
        onPaired={async (server, stillHere) => {
          // Whatever was saved for the old pairing is stale, even if the id is reused.
          if (route.replaceId) purgeCache(route.replaceId)
          allowCache(server.id)
          await reload()
          if (stillHere()) {
            toast.success('Server paired')
            replace({ name: 'server', id: server.id })
          }
        }}
      />
    )
  }

  if (route.name === 'server' || route.name === 'resource') {
    const server = servers?.find((s) => s.id === route.id)
    if (server) {
      return (
        <ServerView
          key={server.id}
          server={server}
          resource={route.name === 'resource' ? route : null}
          onBack={back}
          onOpen={(kind, target) => push({ name: 'resource', id: server.id, kind, target })}
          onRepair={() => push({ name: 'pair', url: server.url, replaceId: server.id })}
          onForget={async () => {
            await forget(server.id)
            back()
          }}
        />
      )
    }
  }

  return (
    <ServersView
      servers={servers}
      error={error}
      onRetry={reload}
      onPair={() => push({ name: 'pair' })}
      onOpen={(id) => push({ name: 'server', id })}
    />
  )
}
