@post @threading
Feature: Helical Thread-Milling Post-Processing
  As a CNC Machinist
  I want posting a helical thread-milling setup to emit synchronized helical arcs in both cutting directions and split arcs when required by the post-processor
  So that internal and external thread milling toolpaths run cleanly on both arc-splitting and native-helical CNC controllers

  Scenario: Posting a helical thread-milling setup emits synchronized helical arcs and splits arcs when required by the post-processor
    Given a pure-2d setup with deep-rectangular-box stock
    And a helical-thread-mill operation with a thread-mill cutter
    And the operation uses internal-and-external-thread-post
    When I generate toolpaths for the setup
    And I post G-code for each configured post-processor
    Then the native-helical thread milling G-code emits valid helical passes within line-length limits
    And the arc-splitting thread milling G-code emits valid helical passes within line-length limits
