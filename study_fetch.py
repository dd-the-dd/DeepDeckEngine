import json,time,urllib.request,urllib.parse
out=[];url='https://api.scryfall.com/cards/search?'+urllib.parse.urlencode({'q':'layout:modal_dfc legal:vintage'})
while url:
    d=json.load(urllib.request.urlopen(urllib.request.Request(url,headers={'User-Agent':'card-rules-test/1.0','Accept':'application/json'})))
    out+=[{'name':c['name'],'card_faces':[{k:f.get(k) for k in('name','type_line','mana_cost','oracle_text','power','toughness','loyalty')} for f in c['card_faces']]} for c in d['data']]
    url=d.get('next_page'); time.sleep(0.2)
json.dump(out,open('two_faced.json','w')); print(len(out))
