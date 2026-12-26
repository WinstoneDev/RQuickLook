"use strict"
const q=s=>document.querySelector(s),box=q('article')
function row(text,value=''){
 const d=document.createElement('div'),b=document.createElement('b')
 d.className='line';d.textContent=text;b.textContent=value;d.append(b);box.append(d);return d
}
function removable(text,value,action){
 const button=document.createElement('button')
 button.textContent='×';button.setAttribute('aria-label','Retirer '+text)
 button.onclick=action;row(text,value).append(button)
}
let current,seq=0
async function show(f){
 if(!f)return
 current=f
 const id=++seq
 box.hidden=false
 box.textContent=f.name+' · '+f.size+' octets'
 if(/^image\/(png|jpeg|webp|gif)$/.test(f.type)&&f.size<=8000000){
 const img=new Image(),url=URL.createObjectURL(f)
 img.onload=img.onerror=()=>URL.revokeObjectURL(url)
 img.src=url;box.append(img);return
 }
 const bytes=new Uint8Array(await f.slice(0,65536).arrayBuffer())
 if(id===seq)row(bytes.includes(0)?'Aperçu binaire indisponible':new TextDecoder().decode(bytes)+(f.size>65536?' […]':''))
}
// Rendre le focus : sinon Espace rouvrirait le sélecteur au lieu de basculer l’aperçu.
q('input').onchange=e=>{e.target.blur?.();show(e.target.files[0])}
window.ondragover=e=>e.preventDefault()
window.ondrop=e=>{e.preventDefault();show(e.dataTransfer.files[0])}
const typing=t=>t?.closest?.('input,textarea,select,button,[contenteditable]')
window.onkeydown=e=>{if(e.key==='Escape')box.hidden=true;if(current&&e.code==='Space'&&!typing(e.target)){e.preventDefault();box.hidden=!box.hidden}}
