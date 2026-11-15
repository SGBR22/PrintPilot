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
  for(const id of ['ams-new-printer-id','ams-new-pending-id','ams-new-slot-title','ams-new-brand','ams-new-material','ams-new-color-name','ams-new-color-hex','ams-new-weight-netto','ams-new-weight-remaining'])fields[id]={value:'',textContent:''};
  const state={amsSyncByPrinter:{'1':{pending:[{id:2,material:'PLA',color_hex:'#112233',remain_percent:63}]}}};
  openAmsPendingNewModal(1,2,state);
  assert.equal(fields['ams-new-weight-netto'].value,1000);
  assert.equal(fields['ams-new-weight-remaining'].value,630);
  state.amsSyncByPrinter['1'].pending[0].remain_percent=null;
  openAmsPendingNewModal(1,2,state);
  assert.equal(fields['ams-new-weight-remaining'].value,'');
});

test('RFID pending percent is not shown as a measured gram balance',async()=>{
  const {openAmsPendingNewModal}=await load('printers.js');
  for(const id of ['ams-new-printer-id','ams-new-pending-id','ams-new-slot-title','ams-new-brand','ams-new-material','ams-new-color-name','ams-new-color-hex','ams-new-weight-netto','ams-new-weight-remaining'])fields[id]={value:'',textContent:''};
  fields['ams-new-weight-remaining-label']={textContent:''};
  fields['ams-new-weight-note']={textContent:'',classList:{toggle(){}}};
  const state={amsSyncByPrinter:{'1':{pending:[{id:3,tag_uid:'92A8583200000100',source_unit:'percent',material:'PETG',color_hex:'#ffffff',remain_percent:94}]}}};
  openAmsPendingNewModal(1,3,state);
  assert.equal(fields['ams-new-weight-netto'].value,1000);
  assert.equal(fields['ams-new-weight-remaining'].value,1000);
  assert.equal(fields['ams-new-weight-remaining-label'].textContent,'Стартовый учётный остаток, г');
  assert.ok(fields['ams-new-weight-note'].textContent.includes('94%'));
  assert.ok(fields['ams-new-weight-note'].textContent.includes('не измерение массы'));
});

test('deferred AMS spool remains visible with resolve actions',async()=>{
  const {renderAmsPendingPanel}=await load('printers.js');
  const panel={classList:{toggle(){}},innerHTML:''};fields['ams-pending-panel']=panel;
  renderAmsPendingPanel({printers:[{id:5,name:'Printer 5'}],amsSyncByPrinter:{'5':{pending:[{
    id:12,status:'later',slot_label:'A2',sub_brand:'Maker',material:'PLA',color_hex:'#123456'
  }]}}});
  assert.ok(panel.innerHTML.includes('Отложено · можно подтвердить сейчас'));
  assert.ok(panel.innerHTML.includes("window.openAmsPendingNewModal('5', '12')"));
  assert.ok(panel.innerHTML.includes("window.openAmsPendingExistingModal('5', '12')"));
});

test('untagged binding conflict blocks New and directs operator to Existing or later',async()=>{
  const {renderAmsPendingPanel}=await load('printers.js');
  const panel={classList:{toggle(){}},innerHTML:''};fields['ams-pending-panel']=panel;
  renderAmsPendingPanel({printers:[{id:5,name:'P1S'}],amsSyncByPrinter:{'5':{pending:[{
    id:13,status:'pending',rfid_issue:'untagged_binding_conflict',slot_label:'A1',
    material:'PETG',color_hex:'#ffffff'
  }]}}});
  assert.ok(panel.innerHTML.includes('В слоте уже учтена катушка. Выберите ранее использованную или отложите.'));
  assert.ok(!panel.innerHTML.includes("window.openAmsPendingNewModal('5', '13')"));
  assert.ok(panel.innerHTML.includes("window.openAmsPendingExistingModal('5', '13')"));
  assert.ok(panel.innerHTML.includes("window.deferAmsPending('5', '13')"));
});

test('AMS existing-spool modal lists exact physical and legacy catalog choices with balances',async()=>{
  const {openAmsPendingExistingModal}=await load('printers.js');
  for(const id of ['ams-existing-printer-id','ams-existing-pending-id','ams-existing-slot-title'])fields[id]={value:'',textContent:''};
  fields['ams-existing-spool-select']={value:'',innerHTML:''};
  const state={spools:[
    {id:1,brand:'Brand',material:'PLA',color_name:'Red',weight_remaining:90},
    {id:2,brand:'Legacy',material:'PETG',color_name:'Blue',weight_remaining:235,is_archived:false},
    {id:3,brand:'Old',material:'ABS',weight_remaining:500,is_archived:true}
  ],amsSyncByPrinter:{'5':{pending:[{id:12,slot_label:'A2',material:'PLA'}],available_physical_spools:[{id:101,spool_id:1,brand:'Brand',material:'PLA',color_name:'Red',remaining_weight:80,initial_weight:100}]}}};
  openAmsPendingExistingModal(5,12,state);
  assert.ok(fields['ams-existing-spool-select'].innerHTML.includes('physical:101'));
  assert.ok(fields['ams-existing-spool-select'].innerHTML.includes('catalog:2'));
  assert.ok(fields['ams-existing-spool-select'].innerHTML.includes('235 г · каталожная запись без физического экземпляра #2'));
  assert.ok(!fields['ams-existing-spool-select'].innerHTML.includes('catalog:3'));
});

test('AMS existing-spool submit preserves physical identity and supports legacy catalog spool_id',async()=>{
  const {submitAmsPendingExisting}=await load('printers.js');
  fields['ams-existing-printer-id']={value:'5'};fields['ams-existing-pending-id']={value:'12'};
  fields['ams-existing-spool-select']={value:'catalog:22'};
  const state={amsSyncByPrinter:{'5':{pending:[{id:12}]}}};let sent;
  globalThis.fetch=async(url,options)=>{sent={url,body:JSON.parse(options.body)};return {ok:true,status:200,json:async()=>({})};};
  await submitAmsPendingExisting(null,state);
  assert.equal(sent.url,'/api/v1/printers/5/bambu/ams/pending/12');
  assert.deepEqual(sent.body,{action:'existing',spool_id:22});

  state.amsSyncByPrinter['5'].pending=[{id:12}];fields['ams-existing-spool-select'].value='physical:102';
  await submitAmsPendingExisting(null,state);
  assert.deepEqual(sent.body,{action:'existing',physical_spool_id:102});
});

test('pending AMS print runs render once per run with editable grams and explicit unknown state',async()=>{
  const {renderPrinterCard}=await load('printers.js');
  const state={spools:[],amsPrintRunsByPrinter:{'9':[
    {run_key:'persistent-1',job_name:'Bracket',status:'completed',needs_confirmation:true,pending_reason:'Partial measurement',allocations:[{physical_spool_id:12,grams_used:null}]},
    {run_key:'persistent-1',job_name:'Bracket duplicate update',status:'completed',needs_confirmation:true,allocations:[]},
    {run_key:'already-done',needs_confirmation:false}
  ]},amsSyncByPrinter:{'9':{available_physical_spools:[]}}};
  const html=renderPrinterCard({id:9,name:'Bambu P1S',model:'P1S',connection_type:'bambu_local',is_online:false,total_print_hours:0,nozzle_diameter:0.4},state);
  assert.equal((html.match(/data-ams-run="persistent-1"/g)||[]).length,1);
  assert.ok(html.includes('Измерение частичное: проверьте фактический расход (Partial measurement).'));
  assert.ok(html.includes('value=""'));
  assert.ok(!html.includes('already-done'));
  assert.ok(html.includes('Без расхода'));
});

test('confirming an AMS run posts explicit no usage and refreshes only after success',async()=>{
  const {confirmAmsPrintRun}=await load('printers.js');
  const error={textContent:''};let sent, refreshed=0;
  const card={dataset:{amsRun:'run/1'},closest:()=>({dataset:{printerId:'3'}}),querySelector:s=>s==='.ams-run-status'?{value:'cancelled'}:error,querySelectorAll:()=>[]};
  const button={dataset:{action:'no_usage'},closest:()=>card};
  const state={amsPrintRunsByPrinter:{'3':[{run_key:'run/1',needs_confirmation:true}]}};
  globalThis.fetch=async(url,options)=>{sent={url,body:JSON.parse(options.body)};return {ok:true,status:200,json:async()=>({})};};
  await confirmAmsPrintRun(button,state,async()=>{refreshed++;});
  assert.deepEqual(sent.body,{action:'no_usage',allocations:[],status:'cancelled'});
  assert.equal(refreshed,1);assert.deepEqual(state.amsPrintRunsByPrinter['3'],[]);
});

test('AMS run allocation identity follows the visible spool selection and historical snapshot',async()=>{
  const {buildAmsPrintRunConfirmationAllocations,getAmsRunHistoricalBinding}=await load('printers.js');
  const run={snapshots:{start:[{spool_id:21,physical_spool_id:301,unit_id:2,tray_id:1}]}};
  assert.deepEqual(getAmsRunHistoricalBinding(run,301),{spool_id:21,physical_spool_id:301,unit_id:2,tray_id:1});
  const row={
    querySelector:selector=>selector==='.ams-run-row-spool'
      ? {value:'302',selectedOptions:[{dataset:{spoolId:'22',unitId:'',trayId:''}}]}
      : {value:'16',dataset:{physicalSpoolId:'301'}}
  };
  assert.deepEqual(buildAmsPrintRunConfirmationAllocations([row]),[
    {spool_id:22,physical_spool_id:302,grams_used:16}
  ]);
});

test('AMS run historical identity is omitted when a spool has conflicting historical slots',async()=>{
  const {getAmsRunHistoricalBinding}=await load('printers.js');
  const run={snapshots:{start:[{spool_id:21,physical_spool_id:301,unit_id:0,tray_id:1}],finish:[{spool_id:21,physical_spool_id:301,unit_id:0,tray_id:2}]}};
  assert.equal(getAmsRunHistoricalBinding(run,301),null);
});

test('AMS run UI options include the exact historical binding identity',async()=>{
  const {renderPrinterCard}=await load('printers.js');
  const state={spools:[],amsPrintRunsByPrinter:{'9':[{run_key:'history',needs_confirmation:true,allocations:[{physical_spool_id:301,grams_used:8}],snapshots:{finish:[{spool_id:21,physical_spool_id:301,unit_id:2,tray_id:1}]}}]},amsSyncByPrinter:{'9':{available_physical_spools:[{id:301,spool_id:21,brand:'Brand',material:'PLA',remaining_weight:500}]}}};
  const html=renderPrinterCard({id:9,name:'Bambu P1S',model:'P1S',connection_type:'bambu_local',is_online:false,total_print_hours:0,nozzle_diameter:0.4},state);
  assert.ok(html.includes('value="301" data-spool-id="21" data-unit-id="2" data-tray-id="1" selected'));
  assert.ok(!html.includes('data-physical-spool-id="301"'));
});

test('Bambu job allocation uses the exact assigned physical AMS tray',async()=>{
  const {resolvePrintJobAllocations}=await load('print_ops.js');
  const calls=[];
  const result=await resolvePrintJobAllocations([{spool_id:41,slot_index:1,grams_used:18}],7,
    {printers:[{id:7,connection_type:'bambu_local'}]},async url=>{
      calls.push(url);
      return url.endsWith('/sync')
        ? {available_physical_spools:[{id:501,spool_id:41}]}
        : {trays:[{tray_id:1,unit_id:2,assigned_spool_id:41,physical_spool_id:501}]};
    });
  assert.deepEqual(calls,['/api/v1/printers/7/bambu/ams','/api/v1/printers/7/bambu/ams/sync']);
  assert.deepEqual(result,[{spool_id:41,slot_index:1,grams_used:18,physical_spool_id:501,unit_id:2,tray_id:1}]);
});

test('Bambu job allocation never substitutes a different tray by matching color or material',async()=>{
  const {resolvePrintJobAllocations}=await load('print_ops.js');
  await assert.rejects(()=>resolvePrintJobAllocations([{spool_id:41,slot_index:1,grams_used:18,color_hex:'#ffffff'}],7,
    {printers:[{id:7,connection_type:'bambu_local'}]},async url=>url.endsWith('/sync')
      ? {available_physical_spools:[{id:501,spool_id:41}]}
      : {trays:[{tray_id:0,unit_id:2,assigned_spool_id:41,physical_spool_id:501,color_hex:'#ffffff'}]}),
  /Слот 2: нет подтверждённой привязки/);
});

test('legacy catalog spool keeps the existing spool_id allocation flow',async()=>{
  const {resolvePrintJobAllocations}=await load('print_ops.js');
  const allocation={spool_id:41,slot_index:0,grams_used:18};
  const result=await resolvePrintJobAllocations([allocation],7,
    {printers:[{id:7,connection_type:'bambu_local'}]},async url=>url.endsWith('/sync')
      ? {available_physical_spools:[]}
      : {trays:[]});
  assert.deepEqual(result,[allocation]);
});

test('manual print job idempotency key survives exact retry for legacy and physical allocations',async()=>{
  const {withPrintJobIdempotencyKey,clearPrintJobIdempotencyKey}=await load('print_ops.js');
  const values=new Map();
  const storage={getItem:key=>values.get(key)||null,setItem:(key,value)=>values.set(key,value),removeItem:key=>values.delete(key)};
  const legacy={printer_id:4,spool_allocations:[{spool_id:9,grams_used:12}]};
  const legacyFirst=withPrintJobIdempotencyKey(legacy,storage);
  const legacyRetry=withPrintJobIdempotencyKey(legacy,storage);
  assert.equal(legacyFirst.idempotency_key,legacyRetry.idempotency_key);
  clearPrintJobIdempotencyKey(legacyFirst.idempotency_key,storage);
  const physical={printer_id:4,spool_allocations:[{spool_id:9,physical_spool_id:19,unit_id:0,tray_id:2,grams_used:12}]};
  const physicalFirst=withPrintJobIdempotencyKey(physical,storage);
  const physicalRetry=withPrintJobIdempotencyKey(physical,storage);
  assert.equal(physicalFirst.idempotency_key,physicalRetry.idempotency_key);
  assert.ok(physicalFirst.idempotency_key);
});

test('lost print response retries the original AMS physical spool and slot without resolving changed telemetry',async()=>{
  const {preparePrintJobRequest}=await load('print_ops.js');
  const values=new Map();
  const storage={getItem:key=>values.get(key)||null,setItem:(key,value)=>values.set(key,value),removeItem:key=>values.delete(key)};
  const payload={printer_id:7,job_name:'Phone_Stand.3mf',print_duration_hours:1,weight_used_grams:18,
    spool_allocations:[{spool_id:41,slot_index:1,grams_used:18}]};
  const appState={printers:[{id:7,connection_type:'bambu_local',model:'P1S'}]};
  let resolutions=0;
  const resolveInitialTelemetry=async url=>{
    resolutions++;
    if(url.endsWith('/bambu/ams')) return {trays:[{unit_id:2,tray_id:1,assigned_spool_id:41,physical_spool_id:501}]};
    if(url.endsWith('/bambu/ams/sync')) return {available_physical_spools:[{id:501,spool_id:41}]};
    throw new Error(`Unexpected AMS lookup: ${url}`);
  };

  // First request is prepared and may reach the server, but the response is lost,
  // so its idempotency entry remains in session storage for an exact retry.
  const original=await preparePrintJobRequest(payload,appState,resolveInitialTelemetry,storage);
  assert.equal(original.spool_allocations[0].physical_spool_id,501);
  assert.deepEqual([original.spool_allocations[0].unit_id,original.spool_allocations[0].tray_id],[2,1]);

  // AMS telemetry now shows a replacement physical coil in the same catalog slot.
  // Retrying the unchanged print request must not resolve that new state.
  let replacementLookups=0;
  const retry=await preparePrintJobRequest(payload,appState,async()=>{
    replacementLookups++;
    return {trays:[{unit_id:2,tray_id:1,assigned_spool_id:41,physical_spool_id:777}],
      available_physical_spools:[{id:777,spool_id:41}]};
  },storage);
  assert.equal(resolutions,2);
  assert.equal(replacementLookups,0);
  assert.equal(retry.idempotency_key,original.idempotency_key);
  assert.deepEqual(retry.spool_allocations,original.spool_allocations);
  assert.equal(retry.spool_allocations[0].physical_spool_id,501);
  assert.deepEqual([retry.spool_allocations[0].unit_id,retry.spool_allocations[0].tray_id],[2,1]);
});
