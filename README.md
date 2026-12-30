# RV-QuantTrade 0.9.4

## Retornos de 24 h e sete dias

Em Treino diário ou Comparar 18 estratégias (dinâmico), execute uma nova simulação. Use ao menos 112 dias anteriores ao teste para as duas regras de agenda e mais de 56 para recuperação. Séries curtas podem manter essas contas em caixa. Os relatórios anteriores continuam acessíveis e precisam de recálculo para incluir cycles.

Cada conta Spot tem a mesma fração de exposição, suspensão de novas compras por queda desde o pico, ordem mínima e custos dos dois lados. A posição é marcada ao preço de liquidação em cada fechamento, com venda no fim da série. As estatísticas usam blocos completos a partir da primeira meia-noite de Fortaleza. Último mede o intervalo até o último fechamento, inclusive quando o bloco local ainda está incompleto. Médias incluem períodos sem exposição.

- Manter compra na abertura do teste e vende no fim.
- Tendência compara as médias dos últimos 7 e 28 fechamentos locais à meia-noite. Entra acima de 1,01 e sai abaixo de 0,99 na razão curta/longa.
- Rompimento compra após o fechamento superar os 20 anteriores e vende quando fecha abaixo dos 10 anteriores. Usa 28 dias de aquecimento como tendência.
- Recuperação compra se a variação das últimas 24 h é inferior a −2% e a última hora fechou em alta com volume superior a 1,5 vez a média da mesma faixa nas oito semanas anteriores.
- Agenda mede os retornos de 24 h da mesma hora e dia nas 16 semanas passadas. Requer duas metades de oito semanas com média líquida positiva e pelo menos cinco ganhos em cada. Agenda + volume exige também a confirmação de alta e volume da recuperação.

As últimas três regras testam entradas na hora cheia e saem 24 h depois, sem sobreposição nem reentrada na mesma vela. A saída final pode antecipar o prazo. As estatísticas de padrões são um diagnóstico separado. Selecionam os extremos de frequência de alta e baixa no treino. O teste compara a frequência à dos demais grupos da mesma duração. O indicador forte exige passar no treino e teste pelo limite de Hoeffding com Bonferroni para 796 comparações por série a 5%. A dependência temporal e a seleção entre moedas limitam a interpretação. Preço estável não conta como alta ou baixa. Volume e horário não identificam causas.

O script tools/cycles.py testa janeiro a novembro de 2024, 2025 e 2026, reservando os últimos 168 dias UTC de cada janela e preservando 2026 para comparação final. Sem garantia de independência de estudos anteriores. O programa não envia ordens reais.

## Dia e hora por moeda

Rode um novo treino ou uma comparação dinâmica. A seção Dia e hora mostra o perfil do treino em Fortaleza (UTC−3). Relatórios anteriores podem ser lidos, mas precisam de novo cálculo para obter o mapa. Os cortes de teste e relatórios diários seguem em UTC. Cada célula usa os exemplos de quatro horas completos no treino. Volume na moeda-base e amplitude relativa correspondem à primeira hora. O retorno líquido vai da abertura ao último fechamento das quatro horas. A amostra de cada célula é pequena e janelas consecutivas se sobrepõem.

As três contas aprendem a cada hora com todas as janelas já encerradas, incluindo compras recusadas. A primeira usa direção, volume e amplitude da hora anterior em relação às quatro anteriores e exige 12 ocorrências do contexto. A segunda soma à estimativa líquida a média de três desvios suavizados em relação ao retorno geral, por hora, dia e combinação. Mínimos de 12, 48 e 3 observações e pesos de regularização de 24, 96 e 8 respectivamente. A terceira mantém esse sinal e tenta sair mais cedo. Após alcançar 0,1% líquido em fechamento, se a variação da vela desacelerar, vende na abertura seguinte. Todas exigem previsão positiva e respeitam fração, mínimo e suspensão. A previsão é de quatro horas, mesmo quando há saída antecipada. Os últimos horários sem quatro horas completas ficam fora. O mapa inicial fica fixo para auditoria.

Em Comparar 18 estratégias, escolha **Simular 6 pares · 15 min**. A carteira comum usa o maior retorno previsto positivo de cada hora e uma posição por vez. Empates seguem ordem alfabética. Usa a saída dinâmica. Resultados isolados não são somados. Confira o número de pares se houver erro na coleta. O lote JSON inclui portfolio, os sinais e o mapa de cada moeda. A seleção é experimental e não envia ordens reais.

## Oportunidades perdidas

Na aba Treino diário, abra o treino salvo da versão 0.9.1 ou execute outro. O painel reconstrói duas contas de aprendizado (1 h e 4 h). O JSON exportado pelo painel inclui replay e o botão Baixar análise detalha cada decisão. O servidor local salva os dados de origem. A CLI em Rust e os relatórios dinâmicos não executam essa camada JavaScript.

Para cada horizonte, use as últimas quatro horas encerradas para determinar a direção e classifique a última hora em impulso, neutro ou recuo pelo custo de equilíbrio da operação. Inclua todos os retornos hipotéticos já vencidos, inclusive os de entradas recusadas. Guarde até 336 exemplos horários do período de teste por horizonte. Cada previsão soma os retornos líquidos do contexto e seis vezes a média geral, dividindo por n + 6. Exija 12 exemplos do contexto e expectativa positiva. Os exemplos de quatro horas se sobrepõem e não são amostras independentes. Só uma posição por conta pode ser financiada simultaneamente. Os custos incidem nos dois lados. A suspensão considera o patrimônio no fechamento horário e não antecipa a saída. A liquidação obrigatória ao fim da amostra pode mudar na extensão do teste. A memória é reconstruída em ordem cronológica desde o início do teste e não atravessa janelas distintas.

O indicador de reversão usa o primeiro fechamento que atinge 0,1% líquido antes do fim da hora. É apenas diagnóstico. Os saldos não presumem venda nesse ponto. Rode node tools/replay.cjs para testar e acrescente caminhos de JSONs diários do painel para recalcular. A validação histórica em CI testa duas janelas com custos padrão e elevados. Não há promoção automática de estratégias.

## Treino diário • simulação Spot

Abra o executável. No painel Treino diário escolha par, velas de 1, 5 ou 15 minutos e fonte. O padrão usa BTCUSDT e 90 dias de dados, com 60 de treino inicial e 30 de teste. Configure capital e custos em Capital e risco. Clique em **Treinar e avaliar**. O teste é independente das 18 estratégias da segunda aba. Não há ordens reais, conexão com conta ou operação em segundo plano.

O botão **Abrir último treino deste par** recupera o JSON mais recente do par e intervalo. Para um relatório da Binance, **Atualizar até hoje** mantém o início, o primeiro dia de teste e a configuração anterior e estende o teste até o último dia UTC completo. A execução reproduz o histórico desde o início para reconstruir parâmetros e saldos antes de processar os novos dias. Não soma resultados de testes diferentes. Não usa parâmetros futuros. A atualização requer acesso à internet se faltarem dados. Ao atingir o limite de dias ou velas, inicie outra janela. A atualização não acontece com o programa fechado.

- Pasta padrão no Windows: %LOCALAPPDATA%/RV-QuantTrade. Em Linux: ~/.local/share/RV-QuantTrade. RV_QUANT_HOME permite definir outra raiz.
- history guarda velas públicas por dia, par e intervalo, com verificação de integridade. São preenchidas lacunas de dias completos. Lotes curtos podem repetir a consulta de algumas velas para cobrir o mínimo do coletor. Os dias já íntegros permanecem em disco. O modo offline exige cobertura local completa. Limites de 600 a 350 mil velas, até 365 dias avaliados.
- reports guarda o resultado, as previsões e os parâmetros diários. CSV gera um relatório separado e não alimenta o cache oficial. Para reunir meses selecione arquivos consecutivos do mesmo par com nomes originais. Dias parciais nas pontas ficam de fora. Os relatórios são locais e podem consumir espaço. Não os publique junto com o código.
- Na CLI use `rv-quanttrade daily BTCUSDT-15m.csv --days 15 --report diario.json`. A CLI aceita um CSV, não grava no histórico do painel e exige ao menos um dia anterior de treino.

## Como interpretar

As horas UTC não se sobrepõem. O sinal considera a direção e a amplitude da hora anterior, com corte de 1% entre amplitude alta e baixa. Estima probabilidade de ganho, tamanho de ganho e perda e retorno líquido por grupo. O histórico geral tem peso de 12 observações. A entrada exige 12 observações específicas, expectativa líquida positiva e limites de risco respeitados. A posição simulada abre no início da hora e encerra no último fechamento da hora. O modelo aprende também com horas em que ficou fora. As estimativas são fixas durante o dia e atualizadas após o encerramento. O saque, a alavancagem e a venda a descoberto não fazem parte do modelo.

O alvo de +0,1% líquido na posição mede o tempo até o primeiro fechamento que o alcança. Não dispara venda. A meta de +10% sobre o saldo de abertura mede o dia inteiro, incluindo custos e dias sem entrada. O teto horário usa conhecimento futuro de todas as horas lucrativas, sem trava por perda ou mínimo, apenas como diagnóstico. Não é previsão. A referência diária compra e vende no mesmo dia e a referência contínua compra uma vez. A queda desde o pico é marcada nos fechamentos. A suspensão impede novas entradas e não força a venda antes do fim da hora. O prejuízo pode ultrapassar o limite. Velas e custos fixos não representam fila, liquidez, latência ou execução garantida.

A conta de 24 horas começa com o mesmo saldo em separado. Usa a direção e amplitude do dia anterior com corte de 4%, as mesmas regras de amostra, custos e risco, e mantém cada posição até o fechamento UTC mesmo quando novas entradas são suspensas. No CSV diário as colunas swing_ descrevem essa conta. O painel separa relatórios por versão e reaproveita o histórico das velas.

O CI reconcilia 6 pares e 2 custos nos dados de janeiro a abril e maio a agosto de 2026 (60 e 63 dias iniciais de treino respectivamente, últimos 60 de teste). Gera diario.csv, resumo_diario.csv e 24 JSONs. Há sobreposição com pesquisas anteriores. Resultados históricos não garantem retornos futuros.

# RV-QuantTrade 0.8.1

A versão 0.8.1 mantém as três contas rápidas originais e acrescenta a conta 18, Seletor com confirmação. A auditoria selector_audit refere-se à conta 18. Para cada tipo de sinal do seletor, registra operações hipotéticas sem sobreposição dentro do tipo, independentemente do tamanho mínimo ou da suspensão da conta. Usa as últimas 40 encerradas antes da abertura atual, incluindo histórico anterior ao teste. A média dos retornos líquidos sobre a posição precisa ser positiva nos dois grupos sucessivos de 20. O filtro é experimental. Setembro de 2026 é o teste adicional de 1 minuto após analisar junho e novembro.

## Simulação por minuto

Clique em **Simular 6 pares · 1 min** para consultar BTC, ETH, SOL, BNB, XRP e DOGE contra USDT, com 3 dias anteriores e 1, 3 ou 7 dias completos de teste até o início do dia UTC. Cada par e estratégia tem uma conta independente. O seletor escolhe sinais dentro do par, sem transferir dinheiro entre moedas. A conta de sete dias precisa de histórico suficiente antes de emitir sinais. A visão de 1 minuto destaca o seletor, e as métricas originais de quatro horas continuam separadas. O modo manual aceita CSV de um minuto. Testes longos exigem CSV por causa do limite de 15.000 velas REST.

As três novas contas usam a média das amplitudes relativas de quatro blocos de 15 minutos anteriores. Esta amplitude precisa cobrir os custos de ida e volta. Exigem vela de alta, volume igual ou superior à média horária por vela e, quando houver dados de fluxo, pelo menos metade do volume por compradores agressores e negócios registrados.

- Impulso exige fechamento acima da máxima dos 15 minutos anteriores à vela.
- Recuperação procura reação abaixo da média horária depois de um fundo pelo menos meia amplitude abaixo dela.
- Seletor segue impulso em alta horária e recuperação nos demais casos, bloqueando quedas de duas amplitudes ou mais. Acima de 1% de amplitude reduz o tamanho proporcionalmente, respeitando a ordem mínima.

O alvo é metade da amplitude estimada após custos. O stop usa queda de meia amplitude antes dos custos, limitada a 50%. Os sinais usam fechamentos e execução na próxima abertura. Prazo de 15 minutos, salvo fim do histórico. A volatilidade passada não prevê direção. Preços, liquidez, latência e preenchimento reais podem diferir. Em velas de 15 minutos só há uma observação por operação rápida. Estes sinais são regras experimentais, sem ajuste estatístico. Não há ordens reais.

O CI compara as segundas metades de junho e novembro de 2026 em rapidas.csv, repetindo as decisões com custos 50% maiores. A triagem exige retorno positivo e superior à compra passiva nos dois recortes e cenários, com queda máxima inferior a 10%. As janelas curtas limitam a generalização.

## Histórico da versão 0.7

## Pesquisa de estratégias independentes

As contas 12 a 14 usam somente dados já fechados e executam na abertura seguinte, com a mesma fração de capital, custos e trava de risco. A referência de caixa rende zero. O botão **Simular BTC + ETH** compara 14 contas por ativo. O painel mede excesso sobre comprar e manter e saldo sem o maior ganho, mantendo os demais valores de operação fixos. O nome do JSON indica versão e início do teste.

- Tendência de 7 dias. Na virada UTC, entra quando o retorno semanal líquido estimado pela razão dos dois fechamentos supera zero, sai quando o retorno semanal bruto deixa de ser positivo.
- Rompimento de 7 dias. Entra após fechamento acima da máxima dos sete dias anteriores e sai abaixo da mínima de 48 horas. A vela de decisão fica fora dos extremos.
- Reversão de 24 horas. Compra abaixo da média de 24 horas menos dois desvios populacionais e sai no retorno à média ou após um dia. O último fechamento comparado fica fora da amostra da média.

O experimento adicional usa janeiro a março de 2026 e avalia os últimos 45 dias. O arquivo custos_150.csv repete quatro recortes com taxa e deslizamento multiplicados por 1,5. O critério de triagem é superar caixa e comprar e manter em ambos os ativos, com custos normais e elevados e queda máxima abaixo de 10%. Um resultado isolado não aprova uma regra. Os períodos já vistos são exploratórios. Nenhuma conta envia ordens.

Previsão 24 h compara previsão líquida positiva e saída em 24 h com a conta de saída fixa de 4 h. A conta 24 h filtrada também exige regime favorável ou lateral e pelo menos 1 ATR. As duas usam regressão própria de 24 h, com pelo menos 100 alvos completos em cada treino. Sem amostra suficiente não abrem posição naquele bloco. Suspensão ou fim dos dados podem antecipar a saída. Novembro de 2026 é uma checagem adicional com treino na primeira metade. A auditoria de decisões continua exclusiva da estratégia principal de 4 h.

Abra o executável e clique em **Simular BTC + ETH**. O painel consulta dados públicos de 15 minutos até o início do dia UTC. Reserva 60 dias de histórico inicial e testa os últimos 1, 7, 30 ou 90 dias completos em quatro blocos com treino crescente. Cada par usa seu próprio ajuste e capital simulado. A exportação conjunta contém reports com um resultado por par. Se uma consulta falhar, o painel identifica o erro e permite analisar o par disponível. O modo manual mantém a divisão ao meio ou usa os dias finais escolhidos, com pelo menos 300 velas anteriores. A comparação automática independe da fonte e método manuais.

As primeiras onze contas incluem três variações da entrada principal com a mesma saída dinâmica. Só regime retira a exigência de amplitude, Regime + 0,5 ATR reduz o limite à metade e Só 1 ATR retira o veto de tendência. Todas exigem previsão líquida positiva. A estratégia principal permanece a mesma para permitir a comparação. O painel informa frequência semanal média, custos, tempo em posição e blocos positivos. As contas são experimentos independentes e seus lucros não podem ser somados.

O teste histórico inclui maio a outubro de 2026, com maio a julho como treino inicial e agosto a outubro para avaliação. Os arquivos stress repetem a simulação com taxa e deslizamento 50% maiores. O arquivo resumo.csv compara os cenários de custo original. Janeiro de 2025 está contido na série plurianual. O teste de interface usa resposta simulada para a consulta dupla. A coleta histórica utiliza os arquivos públicos verificados da Binance.

## Versão 0.5.1

A auditoria de decisões do modo dinâmico mostra por bloco o primeiro motivo de cada ação, inclusive posições ocupadas e saídas. A taxa de janelas positivas considera apenas horizontes completos de 4 h, da abertura até o último fechamento, com custos. O simulador pode sair antes. O CSV e o JSON (decision_audit) separam janelas incompletas. A auditoria é retrospectiva e não altera os sinais. Janeiro de 2025 é reprocessado separadamente como teste de regressão e já faz parte do histórico maior.

Abra o executável, escolha Dinâmica filtrada e carregue CSVs consecutivos do mesmo par com 5 ou 15 minutos. Use o painel Análise por operação para selecionar a estratégia, filtrar perdas, navegar pelas entradas e exportar o recorte. Os indicadores de topo e as oportunidades sem entrada continuam referentes à estratégia principal. Somente simulação.

## Experimento 0.5

Mantivemos as previsões da versão 0.4. A estratégia principal rejeita baixa e reversão de baixa e exige que o retorno líquido estimado de quatro horas seja pelo menos um ATR relativo. O ATR é a média simples da amplitude verdadeira das últimas quatro horas dividida pelo fechamento anterior. O campo reward_risk é a previsão líquida dividida por dois ATRs relativos. É uma medida de escala, sem garantia de perda máxima.

O regime usa somente barras encerradas. Se o movimento da última hora e o das três anteriores têm direções opostas e ambos excedem um ATR, registra possível reversão. Nos demais casos, o deslocamento de quatro horas dividido pela soma dos movimentos absolutos classifica alta acima de 0,25, baixa abaixo de −0,25 e lateral nos demais casos. São heurísticas experimentais.

O controle Dinâmica 0.4 usa as entradas originais sem os novos filtros. As alternativas de prazo fixo, stop móvel de 1% sobre o maior fechamento desde a entrada e stop de dois ATRs da entrada também usam a regra original. As três encerram em até quatro horas. O sinal do stop é observado no fechamento e executado na abertura seguinte. Cada conta tem saldo próprio e pode entrar em horários diferentes. Comprar e manter usa a mesma exposição inicial e suspensão.

O gráfico de operação liga abertura de entrada, fechamentos e saída em pontos igualmente espaçados. As excursões favorável e adversa usam máximas e mínimas das barras mantidas e o preço de saída. Diagnósticos são retrospectivos. Alcançar um preço máximo não assegura execução nesse preço. No JSON, ledger contém a estratégia principal e comparison_ledgers segue a ordem das demais linhas. O CSV exclui o vetor path.

O CI baixa arquivos mensais oficiais para BTC e ETH em dois períodos separados de 15 min (jan/2022 a fev/2023 e abr/2023 a dez/2025). Março/2023 foi excluído dos dois pares por intervalo irregular no BTC. Cada período reinicia o modelo e o saldo. A primeira metade é histórico inicial e a segunda é avaliada em quatro blocos com treino crescente. Abril de 2026 em 5 min é outro teste independente, também dividido ao meio. O CI verifica o controle contra o binário compilado da 0.4 e reconcilia saldos. Essas amostras incluem períodos já explorados. Resultados de pesquisa não são uma validação prospectiva.

## Histórico de uso do painel e versões anteriores

Simulador local de pesquisa, sem acesso à conta e sem transmissão de ordens. A opção **Saída dinâmica** está selecionada por padrão. Para reproduzir o motor anterior, escolha **Seleção clássica**. As instruções sobre cinco modelos, validação de limiares, grupos fixos e seleção de caixa abaixo se referem ao modo clássico.

## Usar o novo modo

Abra o executável e selecione Binance, CSV ou Demo. Use intervalos de 5 ou 15 minutos. No seletor CSV, selecione juntos os arquivos mensais originais do mesmo par e intervalo com nomes como BTCUSDT-15m-2025-01.csv. O programa ordena por data e rejeita lacunas, sobreposições e formatos mistos. Os CSVs não trazem o símbolo nas linhas, por isso a conferência do par depende do nome. Até 64 MB e 350 mil velas (mínimo 600). A consulta REST continua limitada a 15 mil velas. A demonstração usa dados artificiais. A CLI aceita um arquivo com o comando `rv-quanttrade dynamic arquivo.csv --report resultado.json`.

## Decisões e avaliação

O experimento usa duas regressões ridge independentes, ajustadas no início de cada uma das quatro janelas da segunda metade do histórico. Cada alvo de treinamento termina antes do primeiro instante de teste da janela. A primeira metade serve de histórico inicial. Nenhum filtro de aprovação do motor clássico se aplica a este experimento. O modelo usa retornos móveis de 15 minutos, uma e quatro horas, mais cinco minutos quando disponíveis. Inclui amplitude, volume, desequilíbrio do volume agressor e atividade relativa por número de negócios. CSVs de seis colunas e Demo não fornecem os dois últimos indicadores. A coleta REST no painel mantém os dados extras. A exportação antiga via fetch continua com seis colunas.

A entrada exige previsão de quatro horas positiva após custos, com uma única posição. A cada abertura subsequente, a previsão bruta de uma hora negativa determina a saída. O limite de quatro horas, a suspensão por queda patrimonial ou o fim da amostra também encerram a operação. Não há reentrada na mesma abertura. As previsões usam apenas velas fechadas. A simulação supõe execução na próxima abertura com slippage, sem latência adicional. O patrimônio é marcado a cada fechamento pelo valor estimado de liquidação, com saída na abertura seguinte se atingir a perda limite. Não há garantia de preço nem proteção intravela. As janelas compartilham o saldo e as posições.

O controle de quatro horas segue a mesma regra de entrada com saída no prazo. Comprar e manter usa a mesma fração inicial, sujeito à mesma suspensão. Os pontos no gráfico são saldos marcados ao fim de cada janela. O JSON inclui configurações e histórico da saída dinâmica. Os dois CSVs exportam operações e períodos de quatro horas positivos sem entrada. Esses períodos retrospectivos se sobrepõem, incluem posições já abertas e não podem ser somados como lucro disponível. Os intervalos finais sem quatro horas completas não entram nesse diagnóstico.

Na versão 0.4, o CI comparava as duas versões por mês e no primeiro trimestre agregado de 2025 (15 min), além de abril de 2026 (5 min), para BTCUSDT e ETHUSDT. O trimestre reutiliza os meses individuais. Os testes não comprovam rentabilidade.

## Histórico da versão 0.3 e modo clássico

## Novidades da versão 0.3

Importe também o CSV Spot original da Binance sem cabeçalho (12 campos, ms ou µs). O programa usa OHLCV e normaliza os horários. Um arquivo por ativo. Confira o par e a origem antes de importar. O programa não verifica o checksum de CSV local. O coletor de arquivos mensais verifica o ZIP oficial.

No painel ou em `research arquivo.csv --group 4 --report pesquisa.json`, use grupos de 1, 4 ou 16 velas. Isso agrega também os indicadores, sempre a partir da primeira vela, sem sobreposição. O bloco final incompleto é descartado. Mínimo de 600 barras agregadas. As decisões usam a barra anterior. O drawdown só é medido no fim da operação.

A seleção exige no mínimo 10 operações em validação e resultado positivo também sob custo adicional de 0,05% sobre o valor líquido de saída. A pontuação subtrai metade do drawdown normal do retorno sob estresse. Os coeficientes são experimentais. A suspensão no teste permanece entre janelas. Empates mantêm o primeiro candidato. O relatório informa o primeiro motivo de exclusão de cada limiar. O Brier de referência usa a proporção positiva do treino por janela. Compare apenas previsões sobre as mesmas amostras. O JSON inclui todas as configurações avaliadas e as operações da seleção. O CSV exporta as operações da seleção. O modelo Ridge usa retorno decimal como limiar, os demais usam probabilidade.




Motor experimental de pesquisa quantitativa e simulação de criptomoedas, com núcleo **Rust** e painel local. **Não acessa contas, não recebe chaves, não envia ordens e não movimenta dinheiro real.** Parâmetros de pesquisa não são recomendações.

## Executar no Windows

1. Em [Actions](https://github.com/robsonmoraisdesign-netizen/RV-QuantTrade/actions), abra a compilação mais recente aprovada e baixe o artefato `rv-quanttrade-windows-latest`.
2. Extraia o ZIP e abra `rv-quanttrade.exe`. O navegador abrirá o painel local (127.0.0.1); mantenha o console aberto. Não é necessário instalar Rust ou Python para usar o executável. O modo Binance usa o curl do sistema e internet.
3. Escolha **Binance** para consultar OHLCV públicos, **CSV** para importar um conjunto local ou **Demo** para dados fictícios.
4. Configure capital, fração, custos e limite de drawdown; execute a pesquisa. A unidade do capital é a moeda de cotação do par (USDT para BTCUSDT), não reais.
5. Compare resultados, veja quatro janelas de teste e exporte o JSON.

O painel não é um serviço hospedado, não faz trading em tempo real e não tem acesso a dados privados. Fechar o console encerra o servidor local.

## CLI

```powershell
.\rv-quanttrade.exe --help
.\rv-quanttrade.exe demo
.\rv-quanttrade.exe research-demo
.\rv-quanttrade.exe research data\btc.csv --capital 100 --fraction 0.10 --report resultado.json
.\rv-quanttrade.exe dashboard
```

`demo` e `backtest` preservam o modelo logístico da 0.1; `research-demo` e `research` executam a comparação walk-forward. **Demo usa exclusivamente dados fictícios.** A opção `--confidence` só se aplica ao modo legado; o walk-forward ajusta os limiares apenas na validação.

### Obter dados
A interface usa o endpoint público Binance Spot via curl e rejeita velas ausentes, duplicadas ou incompletas. Cada pesquisa requer 600–15.000 velas em um único intervalo. O arquivo CSV tem cabeçalho `open_time,open,high,low,close,volume` (milissegundos UTC, sem milhares ou vírgulas decimais).

Também é possível coletar arquivos históricos mensais oficiais com Python 3.10+ (apenas biblioteca padrão):
```sh
python tools/download_archive.py --symbol BTCUSDT --interval 15m --month 2025-01 --output data/btc.csv
cargo run --release --locked -- research data/btc.csv --report resultado.json
```
O script confere SHA-256 publicado pela Binance, mês completo e converte microssegundos para milissegundos quando necessário. O coletor REST Python anterior continua disponível em `tools/fetch_binance.py`. Se a rede bloquear a API, importe um CSV verificado. Nenhum dado sintético é usado como substituição silenciosa.

## Pesquisa walk-forward
- Cinco modelos: regressão logística (probabilidade), ridge (retorno líquido estimado), Random Forest pequena, gradient boosting experimental de árvores rasas e ensemble (média de três probabilidades com filtro de retorno ridge). A implementação de boosting **não** é XGBoost.
- Quatro blocos cronológicos de teste, ocupando a segunda metade dos dados. A janela de treino cresce; cada fold reserva um bloco anterior para validação. O resultado do teste nunca é usado para escolher limiar ou modelo desse mesmo bloco.
- O limiar de cada estratégia e o modelo da seleção global são escolhidos pela pontuação ajustada ao risco na validação, com pelo menos 10 operações, sem violar o limite de drawdown e superando caixa. Se nenhum passar, a política selecionada é caixa.
- Compra simulada na próxima abertura e venda no fechamento da mesma vela, incluindo duas taxas e slippage adverso. Tamanho da posição proporcional ao patrimônio, ordem mínima simulada e suspensão após drawdown.
- Comparação com caixa e estratégia que negocia todo candle, usando as mesmas proteções e custos.
- Métricas: retorno líquido, drawdown, trades, vitórias, precisão e recall dos sinais, Brier das probabilidades quando disponíveis, fator de lucro. Fator de lucro sem perdas aparece como nulo; Brier da seleção pode ser parcial (apenas folds em que o modelo selecionado prevê probabilidade).
- Cada ativo é avaliado em uma carteira independente; não há portfólio multiativos, execução simultânea nem prova de vantagem estatística.

## Parâmetros padrão experimentais
| Parâmetro | Valor |
|---|---:|
| Capital | 100 (moeda de cotação) |
| Fração | 10% |
| Taxa por lado | 0,10% |
| Slippage por lado | 0,05% |
| Ordem mínima | 5 |
| Limite de drawdown | 10% |

## Testes e limitações
GitHub Actions compila Windows e Linux, executa testes unitários, testa o painel por HTTP e roda um workflow de pesquisa histórica em BTCUSDT e ETHUSDT para os intervalos definidos na seção 0.4 usando os arquivos oficiais. Se a rede dos runners bloquear o download, essa etapa falhará explicitamente. Os dados históricos, taxas e execução simplificada não representam fila de ordens, preenchimentos parciais ou perdas intravela. Nenhuma estratégia é aprovada para uso com dinheiro real.

Próximos passos: reforçar validação em vários meses e regimes, calibração de probabilidades, integração WebSocket, armazenamento e paper trading persistente, portfólio multiativos, filtros reais da corretora e posteriormente Testnet com revisão e aprovação separadas.

Não publique arquivos de dados locais, segredos, chaves ou credenciais neste repositório público.

## Referências
- [Binance Spot REST API](https://github.com/binance/binance-spot-api-docs/blob/master/rest-api.md)
- [Binance Market Data Only](https://github.com/binance/binance-spot-api-docs/blob/master/faqs/market_data_only.md)
- [Binance Public Data](https://github.com/binance/binance-public-data)
