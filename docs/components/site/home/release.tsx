import { DeploymentExample } from './deployment-example';
import { Lede, Section, SectionTitle } from './section';

export function Release() {
  return (
    <Section id="releases" labelledBy="release-title">
      <div className="split">
        <div className="split-copy">
          <SectionTitle id="release-title">A broken build never goes live</SectionTitle>
          <Lede>
            The new version starts next to the old one. If it doesn’t answer its health check, the old one keeps serving
            and you get the logs.
          </Lede>
        </div>
        <DeploymentExample />
      </div>
    </Section>
  );
}
