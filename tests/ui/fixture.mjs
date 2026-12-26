// This mock is injected by Playwright only. It is never imported by the application.
export function installFixture() {
  window.isTauri = true;
  const fixture = window.goshellFixture = { calls: [], input: '', unlocked: false, vaultExists: false };
  let keyTrusted = false;
  let callbackId = 1;
  const callbacks = new Map();
  const streams = new Map();
  let hostList = [
    { id:'fixture-api', label:'Production API', hostname:'192.0.2.10', port:22, username:'deploy', group:'Production', tags:['ubuntu','api'], color:'#77dcb6', auth:'key', hasPassword:false, keyId:'key-one', jumpHostId:null },
    { id:'fixture-db', label:'PostgreSQL Primary', hostname:'192.0.2.21', port:2222, username:'postgres', group:'Production', tags:['database'], color:'#79a9ff', auth:'password', hasPassword:true, keyId:null, jumpHostId:null },
    { id:'fixture-stage', label:'Staging Server', hostname:'198.51.100.10', port:22, username:'ubuntu', group:'Development', tags:['staging','docker'], color:'#c397f3', auth:'password', hasPassword:true, keyId:null, jumpHostId:null },
    { id:'fixture-worker', label:'Background Worker', hostname:'192.0.2.31', port:22, username:'deploy', group:'Production', tags:['queue'], color:'#ecb66c', auth:'key', hasPassword:false, keyId:'key-one', jumpHostId:null },
    { id:'fixture-lab', label:'Homelab', hostname:'203.0.113.2', port:22, username:'admin', group:'Personal', tags:['linux'], color:'#85c9da', auth:'password', hasPassword:true, keyId:null, jumpHostId:null },
  ];
  let keyList = [{ id:'key-one',label:'Work laptop',keyType:'ssh-ed25519',fingerprint:'SHA256:ui-fixture-public-fingerprint',publicKey:'ssh-ed25519 PUBLIC_UI_FIXTURE' }];
  let profiles=[];let x11={display:0,hasCookie:false};let google={clientId:'',hasSecret:false,connected:false};let updates={url:'',publicKey:'',autoHours:0,lastChecked:0};let proposal={state:'idle'};let jobNumber=0;let pausedJobs=new Set();fixture.transferJobs=JSON.parse(localStorage.getItem('fixture-transfers')||'[]').map(j=>({...j,state:j.state==='running'?'paused':j.state}));const saveJobs=()=>localStorage.setItem('fixture-transfers',JSON.stringify(fixture.transferJobs));let helloEnabled=false;let recordings=[];fixture.authRequests=[];fixture.transferResolvers=[];let snippetList = [];let dbList=[];let rules=[];let running=[];
  function send(id, text) { const stream = streams.get(id); if (stream) stream.onmessage({ type:'data',seq:++stream.sequence,data:[...new TextEncoder().encode(text)] }); }
  fixture.emitOutput = send;
  // AGEN-AI: event Tauri (listen) dan status agen tiruan
  const listeners = [];
  fixture.emitEvent = (event, payload) => { for (const l of listeners) if (l.event === event) callbacks.get(l.handler)?.({ event, id: l.id, payload }); };
  fixture.agentViews = []; fixture.agentCatalog = { enabled: true, bridge: true, agents: [{ id: 'claude', label: 'Claude Code', program: 'claude', path: '/home/fixture/.local/bin/claude' }, { id: 'codex', label: 'Codex', program: 'codex', path: null }, { id: 'antigravity', label: 'Antigravity', program: 'agy', path: null }] };
  window.__TAURI_INTERNALS__ = {
    transformCallback(fn) { const id = callbackId++; callbacks.set(id,fn); return id; },
    unregisterCallback(id) { callbacks.delete(id); },
    async invoke(command,args={}) {
      fixture.calls.push({command,args: command === 'terminal_open' ? {request:args.request} : args});
      switch(command) {
        case 'db_connections':return structuredClone(dbList);
        case 'db_save':{const c={...args.connection,id:args.connection.id||'db-one',has_password:!!args.connection.password};delete c.password;dbList=[...dbList.filter(x=>x.id!==c.id),c];return c;}
        case 'db_delete':dbList=dbList.filter(x=>x.id!==args.id);return;
        case 'db_connect':return 'db-session';
        case 'db_databases':return fixture.databases??['app'];
        case 'db_use_database':if(fixture.useDatabaseFails)throw {code:'core',message:'database tidak ditemukan'};return true;
        case 'db_tables_in':if(args.database===fixture.slowDatabase)await new Promise(r=>fixture.releaseTables=r);return structuredClone(fixture.tables)??[{schema:'public',name:'hosts',is_view:false}];
        case 'db_columns':return {columns:['Kolom','Tipe','Null','Kunci','Default','Ekstra'],rows:[['id','integer','NO','PRI',null,''],['name','text','YES','',null,'']],affected:null,elapsed_ms:1,truncated:false};
        case 'db_run_atomic':return {affected:args.statements.map(()=>1),in_transaction:false};
        case 'db_foreign_keys':return [];
        case 'db_table_ddl':return 'CREATE TABLE hosts (id integer);';
        case 'db_meta_load':return fixture.dbMeta??null;
        case 'db_meta_save':fixture.dbMeta=args.json;return;
        case 'team_members':case 'team_proposals':return [];
        case 'teams_list':return structuredClone(fixture.teams??[]);
        case 'db_tables':return [{schema:'public',name:'hosts',is_view:false}];
        case 'api_store_load':return fixture.apiStore??'{"Requests":[],"Environments":[],"ActiveEnvId":null,"History":[]}';
        case 'api_store_save':if(fixture.apiSaveFails)throw {code:'core',message:'penyimpanan penuh'};fixture.apiStore=args.jsonText;return;
        case 'db_preview':if(fixture.previewFails)throw {code:'core',message:'tabel tidak terbaca'};if(fixture.tables)return {sql:'SELECT 1',result:{columns:['id','name'],rows:[['1','isi '+args.table]],affected:null,elapsed_ms:2,truncated:false}};return {sql:'SELECT * FROM public.hosts LIMIT 200;',result:{columns:['id','name'],rows:[['1',fixture.cellText??'fixture']],affected:null,elapsed_ms:2,truncated:false}};
        case 'db_dump_ddl':return {create:'CREATE TABLE hosts',after:'',data:true};
        case 'db_run_literals':return {columns:['id','name'],rows:[],affected:null,elapsed_ms:2,truncated:false};
        case 'db_run':return {columns:['result'],rows:[['1']],affected:null,elapsed_ms:2,truncated:false};
        case 'db_disconnect':return;
        case 'forwards_list':return {rules:structuredClone(rules),running:[...running]};
        case 'forward_save':{const r={...args.rule,id:args.rule.id||'rule-one'};rules=[...rules.filter(x=>x.id!==r.id),r];return r;}
        case 'forward_start':running.push(args.id);return;
        case 'forward_stop':running=running.filter(x=>x!==args.id);return;
        case 'forward_delete':rules=rules.filter(x=>x.id!==args.id);return;
        case 'open_external':return;
        case 'connections_list':return structuredClone(profiles);
        case 'connection_save':{const p={...args.profile,id:args.profile.id||'extra-one'};profiles=[...profiles.filter(x=>x.id!==p.id),p];return p;}
        case 'connection_delete':profiles=profiles.filter(p=>p.id!==args.id);return;
        case 'serial_ports':return ['/dev/ttyUSB0'];
        case 'terminal_break':return;
        case 'x11_settings':return {...x11};case 'x11_save':x11={display:args.display,hasCookie:!!args.newCookie||x11.hasCookie};return;
        case 'google_settings':return {...google,ready:!!google.clientId};case 'google_configure':google={clientId:args.clientId,hasSecret:!!args.clientSecret||google.hasSecret,connected:false};return;
        case 'google_import':return false;
        case 'google_login':fixture.googleLogin='pending';return {url:'https://accounts.google.com/o/oauth2/v2/auth?dummy-ui-fixture'};
        case 'google_login_status':if(fixture.googleLogin==='complete')google.connected=true;return {state:fixture.googleLogin||'idle'};
        case 'google_login_cancel':fixture.googleLogin='idle';return;
        case 'google_disconnect':google.connected=false;return;
        case 'cloud_adopt':return;
        case 'google_prune':return 2;
        case 'update_settings':return {...updates};case 'update_configure':updates={url:args.urlValue,publicKey:args.publicKey,autoHours:args.autoHours};proposal={state:'idle'};return;
        case 'update_check':if(args.automatic)return {available:false};if(!updates.url)return {available:false,configured:false};proposal={id:'update-one',version:'0.4.1',notes:'Isolated update fixture',state:'available',done:0,total:2048};return {available:true,id:'update-one',version:'0.4.1'};
        case 'update_status':return {...proposal};case 'update_download':proposal={...proposal,state:'ready',done:2048};return;
        case 'update_cancel':proposal.state='error';return;case 'update_install':return {installed:true};case 'release_config_export':return true;
        case 'transfer_jobs':return structuredClone(fixture.transferJobs);
        case 'transfer_enqueue':{const id='job-'+(++jobNumber);fixture.transferJobs.push({id,hostId:'fixture-api',upload:args.upload,folder:args.folder,file:args.upload?(args.source||'dummy-file'):args.remote,state:'queued',done:0,total:20});saveJobs();return id;}
        case 'transfer_run':{const j=fixture.transferJobs.find(j=>j.id===args.id);pausedJobs.delete(j.id);j.state='running';j.done=10;saveJobs();if(fixture.holdTransfers)await new Promise(resolve=>fixture.transferResolvers.push(resolve));if(pausedJobs.has(j.id)){j.state='paused';saveJobs();throw {code:'cancelled',message:'dummy pause'};}j.done=20;j.state='done';saveJobs();return;}
        case 'transfer_pause':{const j=fixture.transferJobs.find(j=>j.id===args.id);if(j.state==='running'){pausedJobs.add(j.id);fixture.transferResolvers.shift()?.();}j.state='paused';saveJobs();return;}
        case 'transfer_discard':fixture.transferJobs=fixture.transferJobs.filter(j=>j.id!==args.id);saveJobs();return;
        case 'auth_requests':return structuredClone(fixture.authRequests);
        case 'auth_respond':fixture.authRequests=fixture.authRequests.filter(r=>r.id!==args.id);return;
        case 'hello_status':return {available:true,enabled:helloEnabled};
        case 'hello_enable':helloEnabled=true;return;
        case 'hello_disable':helloEnabled=false;return;
        case 'hello_unlock':fixture.unlocked=true;return;
        case 'recording_start':recordings.push({meta:{id:'recording-fixture',title:'Dummy recorded terminal',startedAt:Date.now(),cols:80,rows:24},bytes:1024,active:true});return 'recording-fixture';
        case 'recording_stop':recordings.forEach(r=>r.active=false);return;
        case 'recordings_list':return structuredClone(recordings);
        case 'recording_open':fixture.replayRead=false;return {id:'playback-fixture',meta:recordings[0].meta};
        case 'recording_next':if(fixture.replayRead)return [];fixture.replayRead=true;return [{type:'output',at:0,data:[...new TextEncoder().encode('Isolated encrypted recording fixture')]},{type:'end',at:10,error:null}];
        case 'recording_close':return;
        case 'recording_delete':recordings=[];return;
        case 'recording_export':return true;
        case 'monitor_open':return {id:'monitor-fixture',info:{hostname:'dummy-monitor',os:'Ubuntu fixture',kernel:'Linux fixture',arch:'x86_64',cpu_model:'Dummy CPU',cpu_cores:4,mem_total_bytes:8589934592,mem_used_bytes:2147483648,uptime_secs:3600,load:'0.1 0.2 0.3',disks:[{mount:'/',total_bytes:1000000000,used_bytes:10000000}]}};
        case 'monitor_sample':return {cpu_percent:25,mem_total_bytes:8589934592,mem_used_bytes:2147483648,load1:.1,net_rx_bytes:100000,net_tx_bytes:200000};
        case 'monitor_close':return;
        case 'local_choose':return {id:'local-fixture',path:'C:\\dummy',files:[{name:'local-folder',path:'C:\\dummy\\local-folder',isDir:true,isSymlink:false,size:0,modified:0,permissions:0}]};
        case 'sftp_upload':case 'sftp_download':args.output.onmessage({id:args.transferId,done:10,total:20,file:args.folder?'dummy-folder':'dummy-file'});if(fixture.holdTransfers)await new Promise(resolve=>fixture.transferResolvers.push(resolve));args.output.onmessage({id:args.transferId,done:20,total:20,file:args.folder?'dummy-folder':'dummy-file'});return true;
        case 'transfer_cancel':fixture.relayCancel?.();fixture.transferResolvers.shift()?.();return;
        case 'cloud_status':return {connected:!!fixture.cloudConnected||google.connected,nextcloudConnected:!!fixture.cloudConnected,server:'https://cloud.example.test',login:'dummy'};
        case 'vault_change_password':return fixture.passwordResult??{localChanged:false,notPushed:[],helloFailed:false};
        case 'cloud_sync':if(fixture.cloudFailure)throw {code:'cloud_key',message:'Dummy vault password mismatch'};return {changed:false,pushed:1};
        case 'logs_list':return [];
        case 'host_duplicate':{const h={...hostList.find(x=>x.id===args.id),id:'copy-fixture',label:'Copied host'};hostList.push(h);return h;}
        case 'app_status': return {version:'0.4.0',vaultExists:fixture.vaultExists,unlocked:fixture.unlocked,dataDir:'UI fixture / isolated test data',platform:'x86_64'};
        case 'vault_open': fixture.vaultExists = true; fixture.unlocked = true; return;
        case 'vault_lock': fixture.unlocked = false; return;
        case 'fixture_change_host': hostList=hostList.map(h=>h.id===args.id?{...h,...args.change}:h);return;
        case 'hosts_list': return structuredClone(hostList);
        case 'keys_list': return structuredClone(keyList);
        case 'known_hosts_list': return keyTrusted ? [{id:'trusted',host:'192.0.2.10',port:22,algorithm:'ssh-ed25519',fingerprint:'SHA256:ui-fixture-public-fingerprint',added_at:0}] : [];
        case 'snippets_list': return structuredClone(snippetList);
        case 'host_save': {
          const h = {...args.draft,id:args.draft.id || `fixture-${hostList.length}`,hasPassword:!!args.draft.password}; delete h.password;
          hostList = [...hostList.filter(x=>x.id!==h.id),h].sort((a,b)=>a.label.localeCompare(b.label)); return h;
        }
        case 'host_delete': hostList = hostList.filter(h=>h.id!==args.id); return;
        case 'key_generate': { const key={id:'generated',label:args.label,keyType:'ssh-ed25519',fingerprint:'SHA256:generated-ui-fixture',publicKey:'ssh-ed25519 GENERATED_UI_FIXTURE'};keyList.push(key);return key; }
        case 'key_delete': keyList=keyList.filter(k=>k.id!==args.id);return;
        case 'snippet_save': { const s={id:args.id||'snippet-fixture',label:args.label,command:args.command,updated_at:0,deleted:false};snippetList=[...snippetList.filter(v=>v.id!==s.id),s];return s; }
        case 'snippet_delete': snippetList=snippetList.filter(s=>s.id!==args.id);return;
        case 'trust_host': keyTrusted = true; return;
        case 'terminal_open': {
          if(args.request.kind==='ssh'&&!keyTrusted) throw {code:'unknown_host',message:'Verify fixture host',challenge:{token:'fixture-token',host:'192.0.2.10',port:22,algorithm:'ssh-ed25519',fingerprint:'SHA256:ui-fixture-public-fingerprint'}};
          const id=args.request.requestId; args.output.sequence=0;streams.set(id,args.output);
          setTimeout(()=>send(id,'\r\nIsolated terminal UI fixture\r\n$ '),80);return id;
        }
        case 'terminal_input': {const text=new TextDecoder().decode(new Uint8Array(args.data));fixture.input+=text;if(!fixture.noEcho)send(args.sessionId,text);return;}
        case 'terminal_ack': case 'terminal_resize': return;
        case 'terminal_close': streams.delete(args.sessionId);return;
        case 'audit_list': return {verified:true,problems:[],entries:[{seq:1,ts:1795392000000,device:'fixture',kind:'vault.unlock',target:'fixture',detail:'',ok:true},...(fixture.auditExtra??[])]};
        case 'database_open': return {id:'db-fixture',name:'fixture.sqlite'};
        case 'database_query': return {columns:['name','type'],rows:[['hosts','table']],limited:false,elapsedMs:2};
        case 'database_close': return;
        case 'vault_backup': return 'fixture-backup.goshell';
        case 'sftp_open': return {id:'sftp-fixture',home:'/home/fixture'};
        case 'sftp_list': return [{name:'documents',path:'/home/fixture/documents',isDir:true,isSymlink:false,size:0,modified:0,permissions:493},{name:'readme.txt',path:'/home/fixture/readme.txt',isDir:false,isSymlink:false,size:128,modified:0,permissions:420},{name:'catatan.txt',path:'/home/fixture/catatan.txt',isDir:false,isSymlink:false,size:128,modified:0,permissions:420}];
        case 'sftp_close': return;
        case 'sftp_relay_transfer':{const ev=n=>args.output.onmessage({id:args.transferId,done:n,total:20,file:'x'});ev(5);await new Promise((ok,no)=>{fixture.relayDone=ok;fixture.relayCancel=()=>no({code:'cancelled',message:'dibatalkan'});});return true;}
        case 'sftp_read_text': if(fixture.sftpDead)throw {code:'core',message:'sambungan putus'};return fixture.fileText??'isi awal';
        case 'sftp_write_text': if(fixture.sftpDead)throw {code:'core',message:'sambungan putus'};fixture.fileText=args.content;return;
        case 'plugin:event|listen': { const id = listeners.length + 1; listeners.push({ id, event: args.event, handler: args.handler }); return id; }
        case 'plugin:event|unlisten': return;
        case 'agent_catalog': return structuredClone(fixture.agentCatalog);
        case 'agent_status': return structuredClone(fixture.agentViews);
        case 'agent_approval_answer': case 'agent_stop': case 'agent_give_back': case 'agent_interrupt': return true;
        case 'cli_dict_list': return {categories:[{id:'shortcut',label:'Shortcut',tint:'#888'}],entries:[{id:'clear',category:'shortcut',code:'Ctrl+L',title:'Bersihkan layar',description:'Fixture',isShortcut:true,keystrokeSequence:'\x0c'}],favorites:[]};
        default: throw {code:'fixture',message:`Unmocked command ${command}`};
      }
    },
  };
}
