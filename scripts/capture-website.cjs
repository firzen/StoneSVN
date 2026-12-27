// Capture the real Vue UI with fictional documentation data; no SVN operations.
const { chromium } = require('playwright')
const fs = require('node:fs')
const path = require('node:path')
const screenshots = process.env.SCREENSHOT_DIRECTORY || path.join(__dirname, '../website/assets/screenshots')
// Optional documentation captures include dark Properties, localized panels and product tours.
const baseUrl = process.env.SCREENSHOT_BASE_URL || 'http://127.0.0.1:1420'
const includeDetails = process.env.SCREENSHOT_INCLUDE_DETAILS === '1'
const languages = [['en', 'en-US'], ['zh-CN', 'zh-CN'], ['zh-TW', 'zh-TW'], ['ja', 'ja-JP'], ['ko', 'ko-KR']]
async function openApp(page) {
  for (let attempt = 0; ; attempt++) {
    try {
      await page.goto(baseUrl)
      break
    } catch (error) {
      if (attempt >= 59) throw error
      await new Promise(resolve => setTimeout(resolve, 1000))
    }
  }
  await page.waitForFunction(() => document.querySelector('#app')?.__vue_app__)
  await page.evaluate(async () => {
    const { runtime } = (await import('/src/composables/useSvnRuntime.ts')).useSvnRuntime()
    runtime.initialized = true
    runtime.ready = true
    runtime.error = ''
    await (await import('/node_modules/.vite/deps/vue.js')).nextTick()
  })
  await page.waitForSelector('.workspace-view')
  await page.evaluate(async () => await (await import('/docs/images/workspace-demo.js')).default)
}
async function settle(page) {
  await page.evaluate(async () => {
    await (await import('/node_modules/.vite/deps/vue.js')).nextTick()
    await document.fonts.ready
  })
  await page.mouse.move(1400, 880)
  // Allow CSS transitions to finish before deterministic capture.
  await page.waitForTimeout(450)
}
async function checkDesktopControls(page, locale, theme) {
  const mismatches = await page.evaluate(() => {
    const expected = {
      '.fork-toolbar': 60, '.route-header': 42, '.project-item': 50, '.panel-header': 44, '.fork-status': 24,
      '.workspace-files .file-item': 40, '.file-actions .el-button': 26, '.diff-stats .el-button': 28, '.external-diff': 26,
    }
    return Object.entries(expected).flatMap(([selector, height]) => {
      const nodes = [...document.querySelectorAll(selector)]
      if (!nodes.length) return [`Missing ${selector}`]
      return nodes.filter(el => el.offsetHeight !== height).map(el => `${selector} expected ${height}, got ${el.offsetHeight}`)
    })
  })
  if (mismatches.length) throw new Error(`Control heights for ${locale}/${theme}: ${mismatches.join(', ')}`)
  const file = page.locator('.workspace-files .file-item.selected .file-path')
  if (theme === 'light') await file.click({ button: 'right' })
  else await file.press('Shift+F10')
  const fileMenu = page.locator('.app-context-menu:visible')
  await fileMenu.waitFor()
  if (await fileMenu.locator('.el-dropdown-menu__item').count() !== 3) throw new Error('Missing file menu actions')
  await page.waitForFunction(() => document.activeElement?.closest('.app-context-menu') !== null)
  await page.keyboard.press('Escape')
  await fileMenu.waitFor({ state: 'hidden' })
  const project = page.locator('.project-item').first()
  await project.click({ button: 'right' })
  const menu = page.locator('.app-context-menu:visible')
  const title = await page.evaluate(async () => (await import('/src/i18n/index.ts')).default.global.t('svnTools.title'))
  const branch = menu.getByText(title, { exact: true })
  await branch.waitFor()
  const menuFits = await menu.evaluate(el => getComputedStyle(el).borderRadius === '7px'
    && [...el.querySelectorAll('.el-dropdown-menu__item')].every(item => item.offsetHeight === 30))
  if (!menuFits) throw new Error(`Project menu dimensions changed for ${locale}/${theme}`)
  await branch.click()
  const dialog = page.locator('.el-dialog:visible')
  await dialog.locator('.directories button').first().waitFor()
  await dialog.locator('.el-radio-button').nth(1).click()
  await dialog.locator('textarea').waitFor()
  const viewport = page.viewportSize()
  await page.setViewportSize({ width: 800, height: 540 })
  await settle(page)
  const fits = await dialog.evaluate(el => getComputedStyle(el).borderRadius === '10px'
    && el.querySelector('.el-dialog__footer').getBoundingClientRect().bottom <= innerHeight
    && el.querySelector('.el-dialog__body').scrollWidth <= el.querySelector('.el-dialog__body').clientWidth)
  if (!fits) throw new Error(`Branch dialog overflow for ${locale}/${theme}`)
  await dialog.locator('.el-dialog__headerbtn').click()
  await dialog.waitFor({ state: 'hidden' })
  await page.setViewportSize(viewport)
  await page.locator('.diff-stats .el-button').first().click()
  await dialog.locator('.source-row').first().waitFor()
  await dialog.locator('.el-dialog__headerbtn').click()
  await dialog.waitFor({ state: 'hidden' })
}

async function checkAdaptiveLayout(page, locale) {
  const navigate = name => page.evaluate(async name => {
    await document.querySelector('#app').__vue_app__.config.globalProperties.$router.push({ name })
  }, name)
  const viewport = page.viewportSize()
  await navigate('log')
  await page.waitForSelector('.log-table .revision-check')
  await page.locator('.revision-check').first().check()
  for (const width of [800, 1024, 1440]) {
    await page.setViewportSize({ width, height: width === 800 ? 600 : 900 })
    await settle(page)
    const fits = await page.locator('.log-content').evaluate(el => {
      const table = el.querySelector('.el-table__body-wrapper .el-scrollbar__wrap')
      const date = el.querySelector('.el-date-editor').getBoundingClientRect()
      const actions = el.querySelector('.filter-actions').getBoundingClientRect()
      const footer = el.querySelector('.log-pagination').getBoundingClientRect()
      return table.scrollWidth <= table.clientWidth + 1 && date.right <= actions.left
        && footer.bottom <= innerHeight && el.querySelector('.revision-check').checked
        && Boolean(el.querySelector('.row-author')) === (el.clientWidth < 680)
    })
    if (!fits) throw new Error(`Timeline overflow or lost selection at ${width}px for ${locale}`)
    if (width === 800) {
      await page.locator('.revision-link').first().click()
      await page.locator('.log-dialog .detail-path').first().waitFor()
      await page.locator('.log-dialog .el-dialog__headerbtn').click()
      await page.locator('.log-dialog').waitFor({ state: 'hidden' })
    }
  }
  await page.locator('.revision-check').first().uncheck()
  await navigate('checkout')
  await page.setViewportSize({ width: 800, height: 600 })
  await settle(page)
  const browse = await page.locator('.checkout-form .browse-button').evaluateAll(nodes =>
    nodes.map(node => ({ width: node.offsetWidth, right: node.getBoundingClientRect().right, height: node.offsetHeight })))
  if (browse.length !== 2 || browse.some(b => b.width < 90 || b.height !== 30 || b.right !== browse[0].right)) {
    throw new Error(`Checkout browse buttons do not align for ${locale}`)
  }
  await page.getByRole('tab', { name: 'Git', exact: true }).click()
  if (await page.locator('.checkout-form .browse-button').count() !== 1) throw new Error('Git destination picker missing')
  await page.getByRole('tab', { name: 'SVN', exact: true }).click()
  await page.setViewportSize(viewport)
}

async function main() {
  fs.mkdirSync(screenshots, { recursive: true })
  const browser = await chromium.launch({ headless: true, ...(process.env.PLAYWRIGHT_CHANNEL ? { channel: process.env.PLAYWRIGHT_CHANNEL } : {}) })
  try {
    for (const [lang, locale] of languages) {
      const context = await browser.newContext({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: 1, locale })
      try {
        const page = await context.newPage()
        const errors = []
        page.on('pageerror', error => errors.push(error.message))
        // Keep screenshots independent of which stable release is live.
        await page.route('https://api.github.com/repos/firzen/StoneSVN/releases/latest', route =>
          route.fulfill({ json: { tag_name: `v${require('../package.json').version}` } }))
        await openApp(page)
        await page.evaluate(async locale => {
          const app = document.querySelector('#app').__vue_app__
          const store = (await import('/src/stores/workspace.ts')).useWorkspaceStore(app.config.globalProperties.$pinia)
          store.organization.groups[0].name = { 'en-US': 'Sample Projects', 'zh-CN': '示例项目', 'zh-TW': '範例專案', 'ja-JP': 'サンプルプロジェクト', 'ko-KR': '예제 프로젝트' }[locale]
          ;(await import('/src/i18n/index.ts')).default.global.locale.value = locale
          ;(await import('/src/composables/useSettings.ts')).useSettings().updateSettings({ language: locale, theme: 'light' })
        }, locale)
        await page.setViewportSize({ width: 800, height: 900 })
        await page.evaluate(() => document.fonts.ready)
        const compactToolbarFits = await page.locator('.fork-toolbar').evaluate(toolbar => {
          const actions = toolbar.querySelector('.toolbar-actions')
          const language = toolbar.querySelector('.toolbar-language')
          return actions.scrollWidth === actions.clientWidth
            && getComputedStyle(language).display === 'none'
            && toolbar.clientHeight < actions.clientHeight * 2
        })
        if (!compactToolbarFits) throw new Error(`Compact toolbar does not fit for ${lang}`)
        await page.setViewportSize({ width: 1440, height: 900 })
        if (await page.locator('.project-group').count() !== 2
          || await page.locator('.project-item').count() !== 3
          || await page.locator('.project-copy strong').first().textContent() !== 'Stone Demo') {
          throw new Error(`Missing grouped projects or display name for ${lang}`)
        }
        const search = page.locator('.project-search input')
        await page.locator('.group-toggle').first().click()
        await search.fill('Stone Demo')
        await page.waitForFunction(() => document.querySelectorAll('.project-item').length === 1)
        if (!await page.locator('.project-item').first().isVisible()) throw new Error(`Search did not reveal collapsed group for ${lang}`)
        await search.clear()
        if (await page.locator('.group-toggle').first().getAttribute('aria-expanded') !== 'false') throw new Error(`Search changed saved collapse state for ${lang}`)
        await page.locator('.group-toggle').first().click()
        // Verify the visible commit column against the fictional workspace.
        const commitSizeLabel = await page.evaluate(async () => (await import('/src/i18n/index.ts')).default.global.t('properties.size'))
        await page.evaluate(() => { void document.querySelector('#app').__vue_app__.config.globalProperties.$router.push({ name: 'commit' }) })
        await page.getByRole('columnheader', { name: commitSizeLabel, exact: true }).waitFor()
        if (await page.locator('.commit-file-row').first().evaluate(row => row.offsetHeight) !== 30) throw new Error(`Wrong commit row height for ${lang}`)
        const formattedSize = `${new Intl.NumberFormat(locale).format(1.5)} KiB`
        await page.getByRole('gridcell', { name: formattedSize, exact: true }).waitFor()
        await page.evaluate(() => { void document.querySelector('#app').__vue_app__.config.globalProperties.$router.push({ name: 'workspace' }) })
        await page.waitForSelector('.workspace-view')
        for (const theme of ['light', 'dark']) {
          await page.evaluate(async theme => {
            (await import('/src/composables/useSettings.ts')).useSettings().updateSettings({ theme })
          }, theme)
          await settle(page)
          if (await page.locator('.conflict-badge').textContent() !== '3'
            || await page.locator('.incoming-badge:not(.conflict-badge)').textContent() !== '2') {
            throw new Error(`Missing documentation toolbar badges for ${lang}/${theme}`)
          }
          const kind = await page.evaluate(async () => (await import('/src/stores/workspace.ts')).useWorkspaceStore(document.querySelector('#app').__vue_app__.config.globalProperties.$pinia).repositoryKind)
        if (kind !== 'svn') throw new Error('Documentation capture must stay in the fictional SVN workspace')
        const actual = await page.evaluate(async () => (await import('/src/i18n/index.ts')).default.global.locale.value)
          if (actual !== locale) throw new Error(`Wrong screenshot locale: ${actual}`)
          const otherFile = page.locator('.workspace-files .file-item').filter({ has: page.locator('.file-path[title="docs/user-guide.md"]') })
          await otherFile.hover()
          await otherFile.locator('.open-file-button').click()
          await page.waitForFunction(() => window.__documentationOpenedFile?.file === 'docs/user-guide.md')
          if (await page.locator('.workspace-files .file-item.selected .file-path').getAttribute('title') !== 'src/config.ts') throw new Error('Opening a file changed the workspace selection')
          await page.locator('.right-panel .open-file-button').click()
          await page.waitForFunction(() => window.__documentationOpenedFile?.file === 'src/config.ts')
          const fontControls = page.locator('.reader-tools .font-controls').first()
          await fontControls.locator('button').last().click()
          await page.waitForFunction(() => getComputedStyle(document.querySelector('.text-lines')).fontSize === '14px')
          const savedSize = await page.evaluate(() => JSON.parse(localStorage.getItem('orcasvn-settings')).diffFontSize)
          if (savedSize !== 14) throw new Error(`Diff font size was not saved: ${savedSize}`)
          await fontControls.locator('button').first().click()
          await page.waitForFunction(() => getComputedStyle(document.querySelector('.text-lines')).fontSize === '13px')
          await settle(page)
          if (await page.locator('.toolbar-actions [aria-controls="blame"], .toolbar-actions [title="Blame"], .toolbar-actions [title="追溯"]').count()) throw new Error('Unexpected Blame toolbar action')
          await page.screenshot({ path: path.join(screenshots, `${lang}-workspace-${theme}.png`) })
          if (includeDetails) await checkDesktopControls(page, locale, theme)
          if (includeDetails && ['en', 'zh-CN'].includes(lang) && theme === 'light') {
            await page.locator('.workspace-layout .center-panel').screenshot({ path: path.join(screenshots, `${lang}-file-status.png`) })
            await page.locator('.workspace-layout .right-panel').screenshot({ path: path.join(screenshots, `${lang}-diff.png`) })
          }
        }
        if (includeDetails) await checkAdaptiveLayout(page, locale)
        await page.evaluate(async () => {
          (await import('/src/composables/useSettings.ts')).useSettings().updateSettings({ theme: 'light' })
          await (await import('/docs/images/workspace-demo.js')).showPropertiesDemo()
        })
        await settle(page)
        const propertyActions = page.locator('#property-page-actions .target-actions button:visible')
        if (await propertyActions.count() < 2) throw new Error(`Missing Properties toolbar actions for ${lang}`)
        const ignoredBadge = page.locator('.property-project-tree .tree-row[title=".cache"] .status-badge')
        const ignoredLabel = await page.evaluate(async () => (await import('/src/i18n/index.ts')).default.global.t('status.ignored'))
        if ((await ignoredBadge.textContent()).trim() !== '⊘' || await ignoredBadge.getAttribute('title') !== ignoredLabel) throw new Error('Properties must show a localized ignored badge')
        await page.screenshot({ path: path.join(screenshots, `${lang}-properties.png`) })
        if (includeDetails) {
          await page.evaluate(async () => {
            (await import('/src/composables/useSettings.ts')).useSettings().updateSettings({ theme: 'dark' })
          })
          await settle(page)
          await page.screenshot({ path: path.join(screenshots, `${lang}-properties-dark.png`) })
          await page.evaluate(async () => {
            (await import('/src/composables/useSettings.ts')).useSettings().updateSettings({ theme: 'light' })
            void document.querySelector('#app').__vue_app__.config.globalProperties.$router.push({ name: 'commit' })
          })
          await page.waitForSelector('.commit-file-row')
          await settle(page)
          await page.screenshot({ path: path.join(screenshots, `${lang}-commit.png`) })
          for (const [file, count] of [['notes/release-checklist.md', 1], ['docs/images/workspace.png', 2], ['src/config.ts', 3]]) {
            const row = page.locator('.commit-file-row').filter({ has: page.locator(`.tree-name[title="${file}"]`) })
            if (await row.locator('.diff-link').count() !== count) throw new Error(`Wrong commit actions for ${file}`)
          }
          await page.locator('.commit-file-row .tree-name[title="src/config.ts"]').dblclick()
          await page.waitForSelector('.diff-view .text-lines')
          const openFile = page.locator('.diff-view .open-file-button')
          await openFile.click()
          await page.waitForFunction(() => window.__documentationOpenedFile?.file === 'src/config.ts')
          const selection = await page.evaluate(() => {
            const codes = [...document.querySelectorAll('.diff-view .text-row code')]
            const range = document.createRange()
            range.setStart(codes[0], 0)
            range.setEnd(codes.at(-1), codes.at(-1).childNodes.length)
            const selected = window.getSelection()
            selected.removeAllRanges()
            selected.addRange(range)
            const result = { actual: selected.toString(), expected: codes.map(code => code.textContent).join('\n') }
            selected.removeAllRanges()
            return result
          })
          const normalize = text => text.replace(/\s+/g, ' ').trim()
          if (normalize(selection.actual) !== normalize(selection.expected)) throw new Error('Diff selection includes gutter labels')
          await settle(page)
          await page.screenshot({ path: path.join(screenshots, `${lang}-comparison.png`) })
          await page.evaluate(async () => { await (await import('/docs/images/workspace-demo.js')).showUpdateDemo() })
          await page.waitForSelector('.update-view')
          await settle(page)
          if (await page.locator('.incoming-badge:not(.conflict-badge)').textContent() !== '2') throw new Error('Incoming badge does not match the demo revisions')
          await page.screenshot({ path: path.join(screenshots, `${lang}-update-incoming.png`) })
          await page.locator('#update-page-actions .header-actions .el-button--primary').click()
          await page.waitForSelector('.progress-row.latest')
          await settle(page)
          await page.screenshot({ path: path.join(screenshots, `${lang}-update-progress.png`) })
          await page.evaluate(() => window.finishDemoUpdate())
          await page.waitForSelector('.result-summary')
          await page.locator('.el-message').waitFor({ state: 'hidden' })
          for (const theme of ['light', 'dark']) {
            await page.evaluate(async theme => { (await import('/src/composables/useSettings.ts')).useSettings().updateSettings({ theme }) }, theme)
            await settle(page)
            await page.screenshot({ path: path.join(screenshots, `${lang}-update-${theme}.png`) })
          }

        }
        if (process.env.SCREENSHOT_INCLUDE_CONFLICTS === '1') {
          for (const kind of ['text', 'property', 'tree']) {
            await page.evaluate(async kind => (await import('/docs/images/workspace-demo.js')).showConflictDemo(kind), kind)
            if (kind !== 'tree') await page.waitForSelector('.conflict-code-compare .monaco-diff-editor')
            else await page.waitForSelector('.tree-details')
            for (const theme of ['light', 'dark']) {
              await page.evaluate(async theme => (await import('/src/composables/useSettings.ts')).useSettings().updateSettings({ theme }), theme)
              await settle(page)
              await page.screenshot({ path: path.join(screenshots, `${lang}-conflict-${kind}-${theme}.png`) })
            }
          }
          await page.evaluate(async () => {
            await (await import('/docs/images/workspace-demo.js')).showConflictDemo('text')
            void document.querySelector('#app').__vue_app__.config.globalProperties.$router.push({ name: 'workspace' })
          })
          await page.locator('.file-path[title="src/shipping-policy.ts"]').click()
          await page.waitForSelector('.right-panel .conflict-preview .monaco-diff-editor')
          for (const theme of ['light', 'dark']) {
            await page.evaluate(async theme => (await import('/src/composables/useSettings.ts')).useSettings().updateSettings({ theme }), theme)
            await settle(page)
            await page.screenshot({ path: path.join(screenshots, `${lang}-conflict-preview-${theme}.png`) })
          }
          await page.locator('.conflict-preview .el-button--primary').click()
          await page.waitForSelector('.diff-view .conflict-inspector')
        }
        await page.evaluate(async () => {
          (await import('/src/composables/useSettings.ts')).useSettings().updateSettings({ theme: 'light' })
          await (await import('/docs/images/workspace-demo.js')).showAuthenticationDemo()
        })
        const authDialog = page.locator('.el-message-box')
        await authDialog.waitFor()
        if (await authDialog.locator('input[autocomplete="username"]').inputValue() !== 'demo') throw new Error('Authentication username was not prefilled')
        await authDialog.locator('input[type="password"]').fill('documentation-password')
        await settle(page)
        if (includeDetails) await page.screenshot({ path: path.join(screenshots, `${lang}-authentication.png`) })
        await authDialog.locator('.el-button--primary').click()
        await page.waitForFunction(() => window.__documentationAuth?.complete)
        if (await page.evaluate(() => localStorage.getItem('orcasvn-settings')?.includes('documentation-password'))) throw new Error('Authentication password was persisted')
        if (includeDetails) {
          await page.evaluate(async () => (await import('/docs/images/workspace-demo.js')).showStashDemo())
          await page.locator('.stash-view .header-actions .el-button--primary').click()
          const changes = page.locator('.diff-file .hunk-card')
          await changes.nth(1).click()
          await settle(page)
          if (await changes.count() !== 2 || await page.locator('.diff-file .hunk-card.selected').count() !== 1) throw new Error('Invalid partial stash demo')
          await page.locator('.diff-file').screenshot({ path: path.join(screenshots, `${lang}-stash.png`) })
        }
        if (errors.length) throw new Error(`Screenshot UI errors: ${errors.join('; ')}`)
        console.log(`${lang}: workspace light/dark + properties${includeDetails ? ' light/dark' : ''} captured; authentication retry verified`)
      } finally {
        await context.close()
      }
    }
  } finally {
    await browser.close()
  }
}
main().catch(error => { console.error(error); process.exitCode = 1 })
