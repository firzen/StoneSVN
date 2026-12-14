// Refresh only actual published dugite-native assets; never synthesize URLs.
const fs = require('node:fs')
const path = require('node:path')
async function main() {
  const tag = process.argv[2]
  if (!/^v\d+\.\d+\.\d+$/.test(tag || '')) throw new Error('Usage: node scripts/update-git-runtime-sources.cjs vX.Y.Z')
  const response = await fetch(`https://api.github.com/repos/desktop/dugite-native/releases/tags/${encodeURIComponent(tag)}`, { headers: { 'User-Agent': 'StoneSVN-runtime-maintenance' } })
  if (!response.ok) throw new Error(`GitHub returned ${response.status}`)
  const release = await response.json()
  if (release.draft || release.prerelease || release.tag_name !== tag) throw new Error('A published stable upstream bundle is required')
  const sources = {}
  for (const asset of release.assets || []) {
    const match = asset.name.match(/-(macOS|ubuntu|windows)-(x64|arm64|x86|arm)\.tar\.gz$/)
    if (!match) continue
    if (!/^sha256:[a-f0-9]{64}$/.test(asset.digest || '')) throw new Error(`Missing published SHA256: ${asset.name}`)
    if (!asset.browser_download_url.startsWith(`https://github.com/desktop/dugite-native/releases/download/${tag}/`)) throw new Error('Unexpected upstream download origin')
    sources[`${match[1]}-${match[2]}`] = { version: tag, url: asset.browser_download_url, sha256: asset.digest.slice(7) }
  }
  for (const target of ['macOS-arm64', 'macOS-x64', 'ubuntu-x64', 'windows-x64']) if (!sources[target]) throw new Error(`Missing supported target: ${target}`)
  fs.writeFileSync(path.join(__dirname, '../src-tauri/src/git/runtime-sources.json'), JSON.stringify(sources, null, 2) + '\n')
  console.log(`Recorded ${Object.keys(sources).length} published bundles from ${tag}; review hashes and run the offline installation test on each target.`)
}
main().catch(error => { console.error(error.message); process.exitCode = 1 })
