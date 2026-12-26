"use strict"
// Exécute app.js avec un faux document. Lancer : node --test demo/app.test.js
const test=require('node:test'),assert=require('node:assert'),fs=require('node:fs'),vm=require('node:vm'),path=require('node:path')

function load(){
 const element=()=>({hidden:true,textContent:'',append(){},setAttribute(){}})
 const article=element(),input=element(),window={}
 const document={querySelector:s=>s==='article'?article:input,createElement:element}
 vm.runInNewContext(fs.readFileSync(path.join(__dirname,'app.js'),'utf8'),{document,window,URL,TextDecoder,Uint8Array,Image:function(){return element()}})
 return{article,input,window}
}
const file={name:'a.txt',size:1,type:'text/plain',slice:()=>({arrayBuffer:async()=>new Uint8Array([97]).buffer})}
const press=(app,code,tag)=>{
 const event={code,key:code==='Space'?' ':code,prevented:false,preventDefault(){this.prevented=true},target:{closest:s=>s.split(',').includes(tag)?{}:null}}
 app.window.onkeydown(event);return event.prevented
}

test('Espace bascule un aperçu ouvert',()=>{
 const app=load();app.input.onchange({target:{files:[file]}})
 assert.equal(app.article.hidden,false)
 assert.equal(press(app,'Space','body'),true)
 assert.equal(app.article.hidden,true)
})
test('Espace reste natif dans un champ ou sur un bouton',()=>{
 for(const tag of['input','textarea','button','[contenteditable]']){
  const app=load();app.input.onchange({target:{files:[file]}})
  assert.equal(press(app,'Space',tag),false,tag)
  assert.equal(app.article.hidden,false,tag)
 }
})
test('Échap ferme toujours',()=>{
 const app=load();app.input.onchange({target:{files:[file]}})
 press(app,'Escape','input');assert.equal(app.article.hidden,true)
})
