// Regression tests execute the real modules with a mocked HTTP boundary.
const {test,beforeEach}=require('node:test');
const assert=require('node:assert/strict');
const fs=require('node:fs');
const path=require('node:path');
const root=path.join(__dirname,'../../src/print_pilot/static/js');
const data=source=>'data:text/javascript;base64,'+Buffer.from(source).toString('base64');
const api=data(fs.readFileSync(path.join(root,'api.js'),'utf8'));
const ui=data(`export const showToast=(...args)=>globalThis.events.push(args); export const closeModalWithAnimation=()=>{};export const openModalWithAnimation=()=>{};export const animateDelta=()=>{};`);
const load=async file=>import(data(fs.readFileSync(path.join(root,file),'utf8')
  .replaceAll("'./api.js'",JSON.stringify(api)).replaceAll("'./kokonut_ui.js'",JSON.stringify(ui))));
let fields;
beforeEach(()=>{
  globalThis.events=[]; fields={};
  globalThis.document={getElementById:id=>fields[id]||null};globalThis.window={};
});

test('preflight preserves short print time and fractional filament weight',async()=>{
  const {applyParsedPreflightData}=await load('print_ops.js');
  for (const id of ['job-hours','job-grams','modal-job-hours','modal-job-grams']) fields[id]={};
  applyParsedPreflightData('test.gcode',{
    print_time_seconds:90,
    total_filament_grams:0.25
  },{printers:[],spools:[]});
  assert.equal(fields['job-hours'].value,0.025);
  assert.equal(fields['modal-job-hours'].value,0.025);
  assert.equal(fields['job-grams'].value,0.25);
  assert.equal(fields['modal-job-grams'].value,0.25);
});

test('dashboard opens print checks and links every workshop section',async()=>{
  const {renderDashboard}=await load('dashboard.js');
  const dashboard=fields['dashboard-container']={innerHTML:''};
  renderDashboard({printers:[],spools:[],jobs:[],maintenance:[]});
  assert.match(dashboard.innerHTML,/switchTab\('ops'\).*workshop-opening-action/);
  for (const tab of ['printers','spools','ops','history','settings']) {
    assert.ok(dashboard.innerHTML.includes(`class="workshop-tile" onclick="window.switchTab('${tab}')"`));
  }
});

test('maintenance failure keeps status and never shows success',async()=>{
  const {executeCompleteMaintenance}=await load('printers.js');
  const state={printers:[{id:1,total_print_hours:100}],maintenance:[{id:1,printer_id:1,status:'OVERDUE'}]};
  let url;globalThis.fetch=async value=>{url=value;return {ok:false,status:500,json:async()=>({detail:'Unavailable'})};};
  await executeCompleteMaintenance(1,state);
  assert.equal(url,'/api/v1/maintenance/1/complete');
  assert.equal(state.maintenance[0].status,'OVERDUE');assert.equal(events.at(-1)[2],'error');
});

test('weigh failure preserves persisted weight',async()=>{
  const {handleSaveWeigh}=await load('spools.js');
  fields['weigh-spool-id']={value:'1'};fields['weigh-input-gross']={value:'700'};
  const state={spools:[{id:1,spool_tare:200,weight_remaining:800}]};
  globalThis.fetch=async()=>({ok:false,status:500,json:async()=>({})});
  await handleSaveWeigh(null,state);
  assert.equal(state.spools[0].weight_remaining,800);assert.equal(events.at(-1)[2],'error');
});

test('connection test checks connected flag and unsaved host',async()=>{
  const {testPrinterConnection}=await load('printers.js');
  for(const [id,value] of Object.entries({'conn-printer-id':'1','conn-printer-type':'moonraker','conn-printer-api-key':'','conn-printer-host':'printer.local','conn-printer-port':'7125'}))fields[id]={value};
  fields['conn-test-result']={classList:{remove(){}},textContent:''};fields['conn-btn-test']={disabled:false};
  let sent;globalThis.fetch=async(url,options)=>{sent=JSON.parse(options.body);return {ok:true,status:200,json:async()=>({connected:false,detail:'Offline'})};};
  await testPrinterConnection({});
  assert.equal(sent.ip_address,'printer.local');assert.ok(!('api_key' in sent));
  assert.equal(events.at(-1)[2],'error');assert.equal(fields['conn-btn-test'].disabled,false);
});

test('rendered printer names and filenames are escaped',async()=>{
  const {renderPrinterCard}=await load('printers.js');
  const attack='<img src=x onerror=alert(1)>';
  const html=renderPrinterCard({id:1,name:attack,model:'Test',kinematics:'CoreXY',connection_type:'moonraker',is_online:true,current_state:'printing',current_job_name:attack,total_print_hours:1,nozzle_diameter:0.4},{});
  assert.ok(!html.includes(attack));assert.ok(html.includes('&lt;img'));
  assert.ok(html.includes('—°C'));assert.ok(!html.includes('215°C'));
});

test('concurrent clicks dispatch one maintenance request',async()=>{
  const {executeCompleteMaintenance}=await load('printers.js');
  const state={maintenance:[{id:2,status:'OVERDUE'}]};let calls=0;
  globalThis.fetch=async()=>{calls++;await new Promise(resolve=>setTimeout(resolve,20));return {ok:true,status:200,json:async()=>({id:2,status:'OK'})};};
  await Promise.all([executeCompleteMaintenance(2,state),executeCompleteMaintenance(2,state)]);
  assert.equal(calls,1);assert.equal(state.maintenance[0].status,'OK');
});

test('untrusted CSS colours and SVG previews are rejected',async()=>{
  const {safeColor,safeImage}=await import(api);
  assert.equal(safeColor('red; background:url(x)'),'#8b8b95');
  assert.equal(safeImage('data:image/svg+xml;base64,PHN2Zz4='),'');
  assert.equal(safeImage('data:image/png;base64,YQ=='),'data:image/png;base64,YQ==');
});

test('AMS pending form converts percent without inventing unknown weight',async()=>{
  const {openAmsPendingNewModal}=await load('printers.js');
  for(const id of ['ams-new-printer-id','ams-new-pending-id','ams-new-slot-title','ams-new-brand','ams-new-material','ams-new-color-name','ams-new-color-hex','ams-new-weight-netto','ams-new-weight-remaining','ams-new-tare'])fields[id]={value:'',textContent:''};
  const state={amsSyncByPrinter:{'1':{pending:[{id:2,material:'PLA',color_hex:'#112233',remain_percent:63}]}}};
  openAmsPendingNewModal(1,2,state);
  assert.equal(fields['ams-new-weight-netto'].value,1000);
  assert.equal(fields['ams-new-weight-remaining'].value,850);
  state.amsSyncByPrinter['1'].pending[0].remain_percent=null;
  openAmsPendingNewModal(1,2,state);
  assert.equal(fields['ams-new-weight-remaining'].value,'');
});
