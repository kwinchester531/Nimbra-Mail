## Action queue (the list header's pill and Actions)

# Actions: the list header's pill opens it, listing what bulk actions are doing.
queue-title = Actions
queue-cancel = Cancel
queue-cancel-all = Cancel all
queue-retry = Retry
# How far an action is: threads with an answer, of all of them.
queue-count = { $done } of { $total }
# An action in line behind another; { $name } is that action's name ("Move to trash").
queue-starts-after = Starts after { $name }
queue-waiting-online = Waiting to go online
# The footer of Actions while offline.
queue-offline-footer = Offline. These go out when you’re back online.
queue-empty = Nothing is waiting to go out.
# The pill while one action runs; { $title } is its name ("Mark as read").
queue-pill-one = { $title } · { $done } of { $total }
# The pill while several run; { $n } is how many.
queue-pill-several = { $n } actions · { $done } of { $total }
# Threads the server refused to move (they are back where they were, until Retry).
queue-failed-move =
    { $n ->
        [one] { $n } couldn’t move
       *[other] { $n } couldn’t move
    }
queue-failed-change =
    { $n ->
        [one] { $n } couldn’t be changed
       *[other] { $n } couldn’t be changed
    }
# Action names; { $name } is a label or folder.
queue-move-to = Move to “{ $name }”
queue-label = Label “{ $name }”
queue-unlabel = Remove “{ $name }”
# A finished action, under its name; { $n } is how many threads.
queue-done-read = { $n } marked read
queue-done-unread = { $n } marked unread
queue-done-starred = { $n } starred
queue-done-unstarred = { $n } unstarred
queue-done-moved = { $n } moved to “{ $name }”
