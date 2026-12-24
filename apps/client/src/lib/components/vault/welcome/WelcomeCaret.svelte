<!--
  A focused text field's caret in a welcome scene, as a text input draws it: drawn past the text without taking room in
  its line, so text that just fits never wraps for it.
-->
<span class="welcome-caret" aria-hidden="true"></span>

<style>
  .welcome-caret {
    display: inline-block;
    width: 1px;
    height: 1.1em;
    margin-left: 1px;
    margin-right: -2px;
    vertical-align: text-bottom;
    background-color: currentColor;
  }
</style>
