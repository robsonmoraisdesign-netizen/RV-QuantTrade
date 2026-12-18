const fs=require('node:fs'),assert=require('node:assert/strict');
const replay=require('../src/replay.js');
const cfg={capital:100,fraction:0.1,min_order:5,fee:0.001,slippage:0.0005,drawdown:0.1};
const mock=Array.from({length:120},(_,i)=>({time:i*3600000,open:100,close:102,action:'expectativa insuficiente',actual:0.016}));
for(const h of [1,4]){
 const run=predictions=>replay({predictions},cfg,h);
 const a=run(mock);
 assert(a.trades>0 && a.equity>100);
 assert.equal(a.rows.findIndex(x=>x.reason==='entrada'),4+h+11);
 const b=run(mock.map((x,i)=>i<60?x:{...x,close:80,actual:-0.202}));
 assert.deepEqual(a.rows.slice(0,60),b.rows.slice(0,60));
 for(const key of ['n','reason','context','estimate'])assert.equal(a.rows[60][key],b.rows[60][key]);
 assert(b.trades<a.trades);
 assert.equal(replay({predictions:mock},{...cfg,min_order:11},h).trades,0);
 assert.equal(run(mock.map(x=>({...x,close:99,actual:-0.013}))).trades,0);
 assert.equal(replay({predictions:mock.map((x,i)=>i<60?x:{...x,close:60})},{...cfg,drawdown:.01},h).halted,true);
}
for(const file of process.argv.slice(2)){
 const data=JSON.parse(fs.readFileSync(file)),report=data.report||data;
 const config=data.config||(file.endsWith('-150.json')?{...cfg,fee:.0015,slippage:.00075}:cfg);
 for(const h of [1,4]){
  const {rows,days,...r}=replay(report,config,h);
  assert(Math.abs(rows.reduce((s,x)=>s+x.pnl,config.capital)-r.equity)<1e-7);
  assert.equal(rows.filter(x=>x.exit).length,r.trades);
  assert.equal(days.at(-1).end,r.equity);
  console.log('REPLAY',file,JSON.stringify(r));
 }
}
