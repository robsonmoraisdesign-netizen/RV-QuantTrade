const fs=require('node:fs'),assert=require('node:assert/strict');
const {selectPortfolio:run}=require('../src/replay.js');
const make=(symbol,signals)=>({config:{symbol},initial:100,settings:{fee:0,slippage:0,fraction:.1,min_order:5,max_drawdown:.1},season:{signals}});
const event=(time,expected,net)=>({time,expected,net,open:100,close:100*(1+net),marks:[100],exit_time:time+4});
const a=make('A',[event(0,.01,.8),event(1,.7,.5),event(4,.1,.1)]);
const b=make('B',[event(0,.02,-.1)]);
const x=run([a,b]);
assert.equal(x.trades,2);
assert.deepEqual(x.ledger.map(r=>r.symbol),['B','A']);
assert.equal(x.equity,99.99);
assert.deepEqual(x,run([b,a]));
assert.equal(run([a,a]),null);
assert.equal(run([make('X',[]),make('Y',[])]).equity,100);
const groups=new Map();
for(const path of process.argv.slice(2)){
 const [symbol,,start,end,scenario]=path.split('/').pop().split('-');
 const group=start+'-'+end+'-'+scenario.split('.')[0],fee=scenario.startsWith('150')?.0015:.001;
 const data=JSON.parse(fs.readFileSync(path));
 const rows=groups.get(group)||[];
 rows.push({config:{symbol},initial:data.initial,settings:{fee,slippage:fee/2,fraction:.1,min_order:5,max_drawdown:.1},first_test:data.days[0].date_ms,last_test:data.days.at(-1).date_ms,step_ms:data.step_ms,season:data.season});
 groups.set(group,rows);
}
if(process.argv.length>2)assert.equal(groups.size,4);
for(const [name,rows] of groups){
 assert.equal(rows.length,6);
 const {ledger,...result}=run(rows);
 let balance=100,end=-1;
 for(const t of ledger){
  assert(t.time>=end && t.exit_time>t.time);
  balance+=t.pnl;end=t.exit_time;
  assert(Math.abs(t.equity-balance)<1e-8);
 }
 assert(Math.abs(result.equity-balance)<1e-8);
 console.log('PORTFOLIO',name,JSON.stringify(result));
 fs.writeFileSync('reports/portfolio-'+name+'.json',JSON.stringify({name,...result,ledger}));
}
