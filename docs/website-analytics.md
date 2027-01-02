# Website analytics

The public site loads GA4 property `G-R6HK7906YM` after the visitor selects Allow on the production origin configured in `lib/site.ts`. Analytics settings at the bottom of each page lets visitors change their choice. The preference stays in local storage. Declining after opting in disables the tag and reloads the page. This preference is separate from Hoplet product telemetry.

## Campaign links

Use a tagged link for external campaigns, for example
[the launch newsletter](https://hoplet.dev/download/?utm_source=newsletter&utm_medium=email&utm_campaign=launch&utm_content=install).

Use lowercase, consistent source, medium and campaign names. Use content to distinguish links within one campaign. Keep personal data, secrets and account identifiers out of URLs. Internal links stay untagged so they do not overwrite acquisition data. Canonical URLs and sitemap entries omit tracking parameters.

The first configuration reads campaign parameters from the current URL when analytics starts. If visitors leave a tagged page before opting in, the campaign may be lost. No pre-consent tracking queue is stored.

## Verification

Keep history-based page changes enabled in GA4 enhanced measurement. The website relies on the Google tag for page views, including Next.js navigation. Avoid adding a second manual page-view handler.

Run `pnpm build && pnpm exec playwright test analytics.spec.ts` from docs. This intercepts the Google script. After publishing, check a tagged visit in GA4 Realtime and confirm a single page view per navigation in Tag Assistant.
