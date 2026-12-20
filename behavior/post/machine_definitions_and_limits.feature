@machines @validation
Feature: Machine Profile Protection and Travel Envelope Limits
  As a CNC Machinist
  I want built-in machine profiles to stay protected while cloning creates editable custom machines and project validation warns when stock exceeds travel limits
  So that I can customize machine definitions safely and catch oversized setups before machining

  Scenario: Attempting to modify, delete, or overwrite a built-in machine profile is rejected
    Given a built-in read-only machine profile
    When I attempt to modify, delete, or overwrite the built-in profile
    Then direct modification, deletion, and overwriting of the built-in profile are rejected

  Scenario: Cloning a built-in machine profile creates an editable custom profile that persists updates
    Given a built-in read-only machine profile
    When I clone the built-in profile to a custom profile and update its settings
    Then the built-in machine profile remains read-only
    And the cloned custom profile persists its updated settings

  Scenario: Project validation warns when setup stock exceeds the target machine's travel envelope
    Given a target machine of class compact-travel-limit
    And a pure-2d setup with oversized-for-machine-travel stock
    When I validate the project
    Then project validation reports validation-warning
