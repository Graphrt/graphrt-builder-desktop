import json,sys,collections
D='/home/bima-pangestu/.cache/graphrt-rounds/round-item378-rerun10/'
rows=[json.loads(l) for l in open(D+'proxy.jsonl')]
by=collections.defaultdict(list)
for r in rows: by[r['phase']].append(r)
for ph,rs in by.items():
    ok=[r for r in rs if r.get('status')==200]
    c=collections.Counter((r.get('answer_model') or r.get('model')) for r in ok)
    print(ph,'calls',len(rs),'ok',len(ok),'non200',len(rs)-len(ok),'refused',sum(1 for r in rs if r.get('refused_by_proxy')),dict(c))
    print('  statuses',collections.Counter(r.get('status') for r in rs), 'errs',collections.Counter((r.get('error') or '')[:60] for r in rs if r.get('status')!=200))
