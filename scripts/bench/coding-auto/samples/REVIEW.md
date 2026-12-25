Somebody else has just finished the task below in this project and says it is done. Do not believe it: look for what is wrong or missing.

1. Go through the task sentence by sentence. For each requirement find the code that does it. Note what is missing or only half done.
2. For a bug report: what is the cause, and is the cause removed everywhere, or only the symptom at one place? Follow the values from where they are made.
3. Write small throwaway checks for the edges of every requirement (nothing, one, exactly at the limit, just before and after it, negative, very large, the same thing twice, wrong input, things happening at the same time) and run them. Work out the expected result from the task, never from what the code prints.
4. Fix what is really wrong, with the smallest change, and add a test for each. Leave alone what is right. Delete the throwaway checks. Run all tests.

If everything is right, change nothing and say so.

The task was:
