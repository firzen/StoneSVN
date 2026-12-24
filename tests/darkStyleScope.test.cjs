const { test } = require('node:test')
const assert = require('node:assert/strict')
const fs = require('node:fs')
const { parse, compileStyle } = require('@vue/compiler-sfc')
const postcss = require('postcss')
for (const file of ['src/views/LogView.vue', 'src/views/WorkspaceView.vue', 'src/layouts/MainLayout.vue', 'src/components/LanguageSwitcher.vue']) {
  test(`${file}: scoped dark component rules never target the theme root`, () => {
    const { descriptor } = parse(fs.readFileSync(file, 'utf8'))
    let themeRules = 0
    for (const style of descriptor.styles.filter(style => style.scoped)) {
      const result = compileStyle({ source: style.content, filename: file, id: 'data-v-regression', scoped: true })
      assert.deepEqual(result.errors, [])
      postcss.parse(result.code).walkRules(rule => {
        if (!/\.(theme-dark|dark)\b/.test(rule.selector)) return
        themeRules++
        for (const selector of rule.selectors) {
          assert.ok(!/^\.(theme-dark|dark)$/.test(selector.trim()), `theme root receives component declarations: ${rule.toString()}`)
        }
      })
    }
    assert.ok(themeRules > 0)
  })
}
