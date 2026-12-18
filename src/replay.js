'use strict';
// One financed position at a time. Shadow examples overlap and are never bookable P&L.
function replayOpportunities(report,cfg,horizon=4){
 const p=report.predictions, windowHours=336;
 const k=(1-cfg.fee)**2*(1-cfg.slippage)/(1+cfg.slippage);
 const rows=[],memory=[],days=[];
 let balance=cfg.capital,peak=balance,dd=0,halted=false,position=null;
 let early=0,reversed=0,missed=0,avoided=0,trades=0,wins=0,captured=0,costs=0;
 let dayStart=balance;
 for(let i=0;i<p.length;i++){
  const x=p[i];
  if(i && x.time-p[i-1].time!==3600000)throw Error('Histórico horário descontínuo');
  if(i>=horizon){
   const old=rows[i-horizon];
   if(old.context)memory.push({context:old.context,net:k*p[i-1].close/p[i-horizon].open-1});
   if(memory.length>windowHours)memory.shift();
  }
  // Use only completed hours to build the signal.
  let context='',n=0,positive=0,estimate=null;
  if(i>=4){
   const last=p[i-1],change=last.close/last.open-1;
   context=(last.close>=p[i-4].open?'alta 4h':'queda 4h')+' / '+
     (change>1/k-1?'impulso':change<-(1/k-1)?'recuo':'neutro');
   let sum=0,pool=0;
   for(const m of memory){
    pool+=m.net;
    if(m.context===context){sum+=m.net;n++;if(m.net>0)positive++;}
   }
   if(n)estimate=(sum+6*pool/memory.length)/(n+6);
  }
  const reason=position?'posição aberta':halted?'suspenso':balance*cfg.fraction<cfg.min_order?'ordem mínima':
    n<12?'amostra insuficiente':estimate<=0?'expectativa insuficiente':'entrada';
  if(reason==='entrada'){
   position={index:i,stake:balance*cfg.fraction,open:x.open};
   trades++;
  }
  // Outcomes are assessed only after the decision. Mark risk at hourly closes.
  const skipped=x.action!=='entrada';
  const opportunity=skipped && x.actual>0;
  if(opportunity)missed++;
  if(skipped && x.target_min!=null && x.target_min<60){early++;if(x.actual<0)reversed++;}
  if(skipped && x.actual<0)avoided++;
  let mark=balance,pnl=0,exit=false;
  if(position){
   const gross=x.close/position.open;
   mark=balance+position.stake*(k*gross-1);
   peak=Math.max(mark,peak);dd=Math.max(dd,1-mark/peak);
   halted=halted||dd>=cfg.drawdown;
   if(i-position.index+1===horizon || i===p.length-1){
    pnl=mark-balance;balance=mark;exit=true;
    costs+=position.stake*gross*(1-k);
    if(pnl>0){wins++;if((position.index===i?opportunity:rows[position.index].missed))captured++;}
    position=null;
   }
  }
  if(!Number.isFinite(mark)||mark<=0)throw Error('Saldo inválido');
  rows.push({utc:new Date(x.time).toISOString(),context,n,positive,estimate,reason,
   original:x.action,net1h:x.actual,missed:opportunity,exit,pnl,mark});
  if(i%24===23){days.push({utc:rows[i].utc.slice(0,10),end:mark,ret:mark/dayStart-1});dayStart=mark;}
 }
 return {version:1,horizon,early,reversed,missed,avoided,trades,wins,captured,costs,equity:balance,drawdown:dd,halted,days,rows};
}
if(typeof module!=='undefined')module.exports=replayOpportunities;

// Rank at entry time only. Realized returns and holding lengths never break ties.
function selectPortfolio(rows){
 if(rows.length<2||rows.some(r=>!r.season))return null;
 const first=rows[0],c=first.settings;
 const symbols=new Set(),events=[];
 for(const row of rows){
  const symbol=row.config.symbol;
  if(!symbol||symbols.has(symbol)||row.initial!==first.initial||
    row.first_test!==first.first_test||row.last_test!==first.last_test||
    row.step_ms!==first.step_ms||['fee','slippage','fraction','min_order','max_drawdown'].some(k=>row.settings[k]!==c[k]))return null;
  symbols.add(symbol);
  for(const s of row.season.signals)if(s.expected>0)events.push({s,symbol});
 }
 events.sort((a,b)=>a.s.time-b.s.time||b.s.expected-a.s.expected||a.symbol.localeCompare(b.symbol));
 let equity=first.initial,peak=equity,drawdown=0,costs=0,wins=0,free=0;
 const ledger=[],k=(1-c.fee)**2*(1-c.slippage)/(1+c.slippage);
 function mark(value){peak=Math.max(peak,value);drawdown=Math.max(drawdown,1-value/peak);}
 for(const {s,symbol} of events){
  if(s.time<free)continue;
  const stake=equity*c.fraction;
  if(drawdown>=c.max_drawdown||stake<c.min_order)break;
  for(const price of s.marks||[s.low])mark(equity+stake*(k*price/s.open-1));
  const pnl=stake*s.net,expense=stake*(1-k)*s.close/s.open;
  costs+=expense;equity+=pnl;mark(equity);wins+=Number(pnl>0);
  free=s.exit_time;
  ledger.push({symbol,time:s.time,exit_time:free,expected:s.expected,stake,pnl,costs:expense,equity});
 }
 return {equity,trades:ledger.length,wins,drawdown,costs,ledger,halted:drawdown>=c.max_drawdown};
}
if(typeof module!=='undefined')module.exports.selectPortfolio=selectPortfolio;
