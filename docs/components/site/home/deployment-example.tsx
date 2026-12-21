'use client';

import { useState } from 'react';
import Link from 'next/link';
import { Check, X } from 'lucide-react';

export function DeploymentExample() {
  const [failed, setFailed] = useState(false);
  const Result = failed ? X : Check;
  return (
    <figure className="deployment">
      <figcaption className="font-display">What happens during a deploy?</figcaption>
      <div role="group" aria-label="Example health check" className="checks">
        <button type="button" aria-pressed={!failed} onClick={() => setFailed(false)}>Check passes</button>
        <button type="button" aria-pressed={failed} onClick={() => setFailed(true)}>Check fails</button>
      </div>
      <div aria-live="polite" aria-atomic="true">
        <div className="route-map">
          <code>api.example.com</code>
          <svg aria-hidden="true" viewBox="0 0 100 60" preserveAspectRatio="none">
            <path d="M0 30 H35 C65 30 35 15 65 15 H100" className={failed ? 'active-path' : ''} />
            <path d="M0 30 H35 C65 30 35 45 65 45 H100" className={failed ? '' : 'active-path'} />
          </svg>
          <div>
            <p>v1.4 <span>{failed ? 'Serving' : 'Previous'}</span></p>
            <p>v1.5 <span>{failed ? 'Failed' : 'Serving'}</span></p>
          </div>
        </div>
        <code className={failed ? 'text-amber' : 'text-sage'}>
          <Result aria-hidden size={16} /> GET /health · {failed ? '503 Unavailable' : '200 OK'}
        </code>
        <p>{failed ? 'Rig keeps v1.4 online. Check the logs before retrying.' : 'Rig switches traffic to v1.5 once it passes the health check.'}</p>
      </div>
      <p className="example-note">Stateless app example. Apps with persistent volumes stop before replacement. <Link href="/docs/cli/deployments-and-logs/">Deployment logs</Link></p>
    </figure>
  );
}
