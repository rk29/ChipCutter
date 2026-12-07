@machines @post @gcode
Feature: Split-by-Tool and Dialect Post-Processing
  As a CNC Machinist
  I want post-processing to support split-by-tool output, inch units with native or expanded canned drill cycles, and 4th-axis rotary dialects
  So that my G-code matches the capabilities of both manual 3-axis routers and 4th-axis CNC mills

  Scenario: Posting a multi-tool setup with a split-by-tool post-processor writes separate ordered G-code files with setup header summaries
    Given a project targeting a split-by-tool post-processor profile
    And a setup containing generated operations that use distinct tools
    When I post G-code for the setup
    Then the posted output contains separate ordered G-code files per tool with setup header summaries
    And the split-by-tool G-code files contain no automatic tool-change commands

  Scenario: Posting with inch units and native canned drill cycles emits inch mode and canned drill cycles, while expanding cycles when required by the post-processor
    Given a setup containing a generated peck-drilling operation across cylindrical holes
    When I post the drilling setup with an inch native canned-cycle post-processor
    And I post the drilling setup with an inch cycle-expanding post-processor
    Then the native inch drilling output emits inch mode with canned drill cycles at scaled hole coordinates
    And the expanded inch drilling output emits linear peck moves without canned cycle commands

  Scenario: Posting a simultaneous 4th-axis setup emits inverse-time feedrates, while a rotary-wrap post-processor maps rotary moves onto the configured linear axis
    Given a 4th-axis rotary setup containing a generated simultaneous rotary operation
    When I post the 4th-axis setup with a simultaneous 4th-axis post-processor
    And I post the 4th-axis setup with a rotary-wrap post-processor
    Then the simultaneous 4th-axis G-code emits inverse-time feedrates with rotary axis motion and restores feed-per-minute mode
    And the rotary-wrap G-code maps rotary travel onto the configured linear axis without raw rotary axis commands
