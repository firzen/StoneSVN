const { test } = require('node:test')
const assert = require('node:assert/strict')
const fs = require('node:fs'), ts = require('typescript'), vm = require('node:vm'), vue = require('vue')
const flush = async () => { await vue.nextTick(); await Promise.resolve(); await vue.nextTick() }
const deferred = () => { let resolve,reject; const promise=new Promise((yes,no)=>{resolve=yes;reject=no});return {promise,resolve,reject} }
const initial = () => ({ branch:'main',branches:['main','feature'],remote_name:'origin',remote_url:'https://example.invalid/repo.git',remote_branch:'main',author_name:'Original',author_email:'original@example.invalid',token:'original-token',blocked:false,has_local_changes:false })
function harness(options={}) {
  const props=vue.reactive({workspace:'/repo',disabled:false})
  const store=vue.reactive({currentPath:'/repo',operationBusy:false,setOperationBusy(value){this.operationBusy=value}})
  const drafts=options.drafts || vue.reactive(new Map()), calls=[],events=[],messages=[]
  let value={...initial(),...options.value},unmount,refreshes=0
  const mocks={
    vue:{...vue,onBeforeUnmount(fn){unmount=fn}},
    'vue-i18n':{useI18n:()=>({t:key=>key})},
    'element-plus/es/components/message/index':{ElMessage:{success:message=>messages.push(message)}},
    '@/stores/workspace':{useWorkspaceStore:()=>store},
    '@/composables/useWorkspace':{useWorkspace:()=>({refreshStatusAfterMutation:async()=>{refreshes++;return true}})},
    '@/utils/gitRepositorySettingsDrafts':{gitRepositorySettingsDrafts:drafts},
    '@/api/git':{
      gitRepositorySettings:async path=>{calls.push(['read',path]);return options.read?options.read(path):JSON.parse(JSON.stringify(value))},
      gitSaveRepositorySettings:async(path,edit)=>{calls.push(['save',path,edit]);if(options.save)return options.save(path,edit);value={...value,remote_url:edit.remote_url===null?value.remote_url:edit.remote_url,remote_branch:edit.remote_branch,author_name:edit.author_name,author_email:edit.author_email,token:'saved-token'};return {...value}},
      gitBranch:async(path,name,create)=>{calls.push(['branch',path,name,create]);if(options.branch)await options.branch(path,name,create);value={...value,branch:name,branches:create?[...value.branches,name]:value.branches}},
    },
  }
  const script=fs.readFileSync('src/components/GitRepositorySettings.vue','utf8').match(/<script setup lang="ts">([\s\S]*?)<\/script>/)[1]
  const context={exports:{},defineProps:()=>props,defineEmits:()=> (...args)=>events.push(args),defineExpose(){},require:name=>{assert.ok(name in mocks,name);return mocks[name]}}
  const scope=vue.effectScope()
  scope.run(()=>vm.runInNewContext(ts.transpileModule(script+'\nexports.actions={form,settings,dirty,busy,error,loading,staleDraft,branchBlocked,selectedBranch,newBranch,load,save,reset,changeBranch};',{compilerOptions:{module:ts.ModuleKind.CommonJS,target:ts.ScriptTarget.ES2020}}).outputText,context))
  return {...context.exports.actions,props,store,drafts,calls,events,messages,unmount:()=>{unmount();scope.stop()},refreshes:()=>refreshes}
}
test('Properties Apply saves only the repository configuration and preserves an unchanged remote URL',async()=>{
  const h=harness();await flush();h.form.authorName='New Author';await h.save()
  const saves=h.calls.filter(call=>call[0]==='save');assert.equal(saves.length,1)
  assert.equal(saves[0][2].token,'original-token');assert.equal(saves[0][2].remote_url,null)
  assert.equal(saves[0][2].author_name,'New Author');assert.equal(h.dirty.value,false)
  assert.equal(h.calls.filter(call=>call[0]==='branch').length,0)
  assert.equal(h.store.operationBusy,false);assert.equal(h.refreshes(),1)
})
test('failed Apply retains inputs and the session draft; reset returns to the loaded values',async()=>{
  const h=harness({save:async()=>{throw new Error('locked config')}});await flush()
  h.form.remoteUrl='https://example.invalid/new.git';h.form.authorName='Draft';await h.save()
  assert.match(h.error.value,/locked config/);assert.equal(h.form.authorName,'Draft');assert.equal(h.drafts.has('/repo'),true)
  assert.equal(h.busy.value,false);assert.equal(h.store.operationBusy,false)
  h.reset();assert.equal(h.form.authorName,'Original');assert.equal(h.dirty.value,false);assert.equal(h.drafts.size,0)
})
test('duplicate Apply cannot execute two configuration saves',async()=>{
  const request=deferred(),h=harness({save:()=>request.promise});await flush();h.form.authorName='New'
  const first=h.save(),second=h.save();assert.equal(h.calls.filter(call=>call[0]==='save').length,1)
  request.resolve({...initial(),author_name:'New',token:'new-token'});await Promise.all([first,second]);assert.equal(h.busy.value,false)
})
test('pending upload or recovery blocks Apply and branch actions, and dirty local files block switching only',async()=>{
  const h=harness({value:{blocked:true}});await flush();h.form.authorName='Draft';h.selectedBranch.value='feature';h.newBranch.value='new'
  await h.save();await h.changeBranch(false);await h.changeBranch(true)
  assert.equal(h.calls.filter(call=>call[0]!=='read').length,0)
  const local=harness({value:{has_local_changes:true}});await flush();local.selectedBranch.value='feature';await local.changeBranch(false)
  assert.equal(local.calls.filter(call=>call[0]==='branch').length,0)
  local.form.authorName='Allowed setting';await local.save();assert.equal(local.calls.filter(call=>call[0]==='save').length,1)
})
test('unsaved configuration blocks switching, while a branch action does not save configuration',async()=>{
  const h=harness();await flush();h.selectedBranch.value='feature';h.form.authorName='Unsaved';await h.changeBranch(false)
  assert.equal(h.calls.filter(call=>call[0]==='branch').length,0)
  h.reset();await h.changeBranch(false)
  assert.deepEqual(Array.from(h.calls.find(call=>call[0]==='branch')),['branch','/repo','feature',false])
  assert.equal(h.calls.filter(call=>call[0]==='save').length,0);assert.equal(h.settings.value.branch,'feature')
})
test('drafts survive leaving the project root and external configuration changes require review',async()=>{
  const drafts=vue.reactive(new Map()),h=harness({drafts});await flush();h.form.authorName='Retained';h.unmount()
  const next=harness({drafts,value:{token:'external-token',author_name:'External'}});await flush()
  assert.equal(next.form.authorName,'Retained');assert.equal(next.staleDraft.value,true);await next.save()
  assert.equal(next.calls.filter(call=>call[0]==='save').length,0)
  next.reset();assert.equal(next.form.authorName,'External');assert.equal(next.staleDraft.value,false)
})
test('late settings loads cannot overwrite another workspace',async()=>{
  const old=deferred(),h=harness({read:path=>path==='/repo'?old.promise:Promise.resolve({...initial(),author_name:'Other'})})
  h.props.workspace='/other';h.store.currentPath='/other';await flush()
  old.resolve({...initial(),author_name:'Late'});await flush()
  assert.equal(h.form.authorName,'Other');assert.equal(h.loading.value,false)
})
