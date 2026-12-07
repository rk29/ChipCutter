@post @threading
Feature: Helical Thread-Milling Post-Processing
  As a CNC Machinist
  I want posting a helical thread-milling setup to emit synchronized helical arcs in both cutting directions and split arcs when required by the post-processor
  So that internal and external thread milling toolpaths run cleanly on both arc-splitting and native-helical CNC controllers

  Scenario: Posting a helical thread-milling setup emits synchronized helical arcs and splits arcs when required by the post-processor
    Given a setup containing generated internal and external helical thread milling operations with a generated thread pitch
    When I generate toolpaths for the setup
    And I post the helical thread milling setup with an arc-splitting post-processor
    And I post the helical thread milling setup with a native-helical post-processor
    Then the native-helical thread milling G-code emits synchronized helical arcs in both cutting directions within line-length limits
    And the arc-splitting thread milling G-code splits helical arcs cleanly within line-length limits
