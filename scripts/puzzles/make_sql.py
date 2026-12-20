"""The migrations of the second edition: the site's puzzles re-rated with their idea (or removed
when the current engine no longer agrees), and the new ones.
    python make_sql.py <enriched_old.jsonl> <audit.jsonl> <enriched_new.jsonl> <lab dir>"""
import json, subprocess, sys
from pathlib import Path
old, audit, new, lab = sys.argv[1:5]
lab = Path(lab)
drop = {}
for l in open(audit, encoding='utf8'):
    a = json.loads(l)
    # A timeout says nothing about the puzzle: keep it.
    if a['verdict'] not in ('ok', 'timeout') and not a['verdict'].startswith('fewer keys'):
        drop[a['id']] = a['verdict']
rows = [json.loads(l) for l in open(old, encoding='utf8')]
keep = [p for p in rows if p['id'] not in drop]
q = lambda s: "'" + s.replace("'", "''") + "'"
vals = ',\n'.join(
    f"  ({q(p['id'])}, {p['rating']}, {q(json.dumps(p.get('continuation') or [], separators=(',', ':')))}, {q(p['features']['payoff'])})"
    for p in keep)
mig = lab / 'supabase' / 'migrations'
reasons = {}
for v in drop.values():
    k = v.split(' at ')[0]
    reasons[k] = reasons.get(k, 0) + 1
(mig / '20261220110000_puzzles_audit_rerate.sql').write_text(f"""-- The site's puzzles checked again with Kairos 2.3.0 (puzzlegen --audit, 1.5M nodes a search):
-- {len(drop)} of {len(rows)} no longer hold ({', '.join(f'{n} {k}' for k, n in sorted(reasons.items()))}) and are removed.
-- The rest are re-rated by the second edition's rating (what finding the move and seeing its
-- idea take, docs/PUZZLES.md) and get Kairos's line past the solution. Each rating moves by the
-- same amount as its initial rating, so what its plays taught is kept.
delete from public.puzzles where id in (
{','.join(chr(10) + '  ' + q(i) for i in sorted(drop))}
);
update public.puzzles p set rating = greatest(100, p.rating + (r.new_rating - p.initial_rating)), initial_rating = r.new_rating,
  continuation = r.cont::jsonb, payoff = r.payoff
from (values
{vals}
) as r(id, new_rating, cont, payoff)
where p.id = r.id;
""", encoding='utf-8', newline='\n')
print('audit:', len(drop), 'dropped', reasons, '|', len(keep), 're-rated')
# The new puzzles, in the site's format with the payoff on top.
flat = Path(new).with_suffix('.flat.jsonl')
with open(flat, 'w', encoding='utf8') as f:
    for l in open(new, encoding='utf8'):
        p = json.loads(l)
        p['payoff'] = p['features']['payoff']
        f.write(json.dumps(p) + '\n')
subprocess.run([sys.executable, str(lab / 'scripts' / 'puzzles_sql.py'), str(flat), '20261220120000'], check=True)
