// 개발용 화면 미리보기(npm run dev). 서버 없이 가짜 데이터로 화면을 띄운다.
// dev.html 은 빌드 입력이 아니라서 이 파일과 Dev.svelte 는 바이너리에 들어가지 않는다.
import { mount } from 'svelte'
import '../screen.css'
import Dev from './Dev.svelte'

mount(Dev, { target: document.querySelector('main') })
