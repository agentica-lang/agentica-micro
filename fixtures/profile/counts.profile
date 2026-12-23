profile total wall_ms=_ steps=170 calls=22 builtin_calls=11 builtin_ms=_ clones=_ drops=_
profile fn calls=1 steps=61 name=main at=counts.agc:18
profile fn calls=5 steps=42 name=down at=counts.agc:7
profile fn calls=8 steps=32 name=double at=counts.agc:3
profile fn calls=5 steps=15 name=block@counts.agc:23:11 at=counts.agc:23
profile fn calls=2 steps=8 name=block@counts.agc:28:62 at=counts.agc:28
profile fn calls=1 steps=7 name=waits at=counts.agc:14
profile fn calls=0 steps=5 name=<native>
profile file calls=22 steps=165 name=counts.agc
profile builtin calls=1 us=_ name=Channel.new
profile builtin calls=1 us=_ name=Channel.recv
profile builtin calls=1 us=_ name=Channel.send
profile builtin calls=1 us=_ name=Int.times
profile builtin calls=1 us=_ name=List.map
profile builtin calls=1 us=_ name=List.reduce
profile builtin calls=1 us=_ name=Result.unwrap_or
profile builtin calls=1 us=_ name=Task.await
profile builtin calls=1 us=_ name=Task.sleep
profile builtin calls=1 us=_ name=Task.spawn
profile builtin calls=1 us=_ name=puts
profile events instructions=174
profile op count=45 share=25.86 clones=_ drops=_ name=step
profile op count=36 share=20.69 clones=_ drops=_ name=const
profile op count=17 share=9.77 clones=_ drops=_ name=return
profile op count=11 share=6.32 clones=_ drops=_ name=call-builtin
profile op count=10 share=5.75 clones=_ drops=_ name=move
profile op count=9 share=5.17 clones=_ drops=_ name=jump-if-false
profile op count=8 share=4.60 clones=_ drops=_ name=mul-i
profile op count=6 share=3.45 clones=_ drops=_ name=call
profile op count=5 share=2.87 clones=_ drops=_ name=add-i
profile op count=5 share=2.87 clones=_ drops=_ name=eq
profile op count=5 share=2.87 clones=_ drops=_ name=tail-call
profile op count=4 share=2.30 clones=_ drops=_ name=sub-i
profile op count=4 share=2.30 clones=_ drops=_ name=lt-i
profile op count=4 share=2.30 clones=_ drops=_ name=closure
profile op count=3 share=1.72 clones=_ drops=_ name=jump
profile op count=1 share=0.57 clones=_ drops=_ name=to-text
profile op count=1 share=0.57 clones=_ drops=_ name=list
profile pair count=32 share=22.86 first=step then=const
profile pair count=9 share=6.43 first=step then=move
profile pair count=9 share=6.43 first=jump-if-false then=step
profile pair count=8 share=5.71 first=const then=mul-i
profile pair count=8 share=5.71 first=mul-i then=return
profile pair count=5 share=3.57 first=move then=call
profile pair count=5 share=3.57 first=const then=eq
profile pair count=5 share=3.57 first=eq then=jump-if-false
profile pair count=4 share=2.86 first=const then=sub-i
profile pair count=4 share=2.86 first=const then=lt-i
profile pair count=4 share=2.86 first=const then=call-builtin
profile pair count=4 share=2.86 first=sub-i then=tail-call
profile pair count=4 share=2.86 first=lt-i then=jump-if-false
profile pair count=4 share=2.86 first=call-builtin then=step
profile pair count=3 share=2.14 first=const then=add-i
profile pair count=3 share=2.14 first=add-i then=jump
profile pair count=3 share=2.14 first=jump then=step
profile pair count=3 share=2.14 first=closure then=call-builtin
profile pair count=2 share=1.43 first=move then=const
profile pair count=2 share=1.43 first=const then=return
