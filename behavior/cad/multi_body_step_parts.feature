@cad @multimodel
Feature: Multi-Body STEP Assemblies and Independent Model Reloading
  As a CNC Machinist
  I want multi-body STEP files and assemblies to import each solid body as an independently selectable part in its relative position and to reload individual models without disturbing sibling parts
  So that I can machine multi-part assemblies and revise individual components without re-importing or losing setup placements

  @ignore
  Scenario: Importing a multi-body STEP file exposes each solid body as an independently selectable part in its relative position
    Given a multi-body STEP file on disk containing distinct solid bodies at generated relative offsets
    When I import the multi-body-step
    Then the project exposes each solid body as an independently selectable part model
    And every imported solid body preserves its initial relative position from the STEP file within geometric tolerance

  @ignore
  Scenario: Importing a STEP assembly with positioned and repeated sub-parts preserves each distinct instance and its placement
    Given a STEP assembly file on disk containing positioned and repeated sub-part instances
    When I import the step-assembly
    Then the project creates a distinct selectable part entry for every assembly instance
    And every imported assembly instance preserves its initial relative orientation and position within geometric tolerance

  @ignore
  Scenario: Moving one body of a multi-body STEP model in a setup leaves sibling bodies undisturbed and keeps bound operations aligned
    Given a project with an imported multi-body STEP model and a 3-axis setup
    And a machining operation bound to a feature on one body of the multi-body STEP model
    When I reposition the targeted body inside the setup
    And I generate toolpaths for the setup
    Then sibling bodies in the setup remain at their prior positions
    And the machining operation bound to the moved body aligns its toolpath with the body's new placement

  @ignore
  Scenario: Reloading one part model in a multi-model project rebinds its selections while preserving untouched sibling models
    Given a multi-model project containing two part models with setup placements and bound machining operations
    When I reload a revised part model for the first model with a moved machined feature
    Then the operation on the reloaded part model rebinds to the moved feature and is flagged for regeneration
    And the untouched sibling part model preserves its setup placement and bound operation selections without invalidation
