@post @threading
Feature: Helical Thread-Milling Post-Processing
  As a CNC Machinist
  I want posting a helical thread-milling setup to emit synchronized helical arcs in both cutting directions and split arcs when required by the post-processor
  So that internal and external thread milling toolpaths run on both arc-splitting and native-helical CNC controllers

  Scenario Outline: Posting a helical thread-milling setup with a <mode> post-processor emits valid helical passes
    Given a pure-2d helical thread-milling project with internal hole and external boss operations
    When I generate toolpaths for the setup
    And I post G-code using a <mode> thread-milling post-processor
    Then the <mode> thread milling G-code emits valid helical passes within line-length limits

    Examples:
      | mode           |
      | native-helical |
      | arc-splitting  |
